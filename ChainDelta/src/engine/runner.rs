use crate::{
    targets::executor::{HttpExecutor, SHMEM_SIZE},
    targets::{TargetExecutor, TargetPair},
    inputs::mutator::JsonRpcMutator,
    config::FuzzerConfig,
    observers::differential::CoverageDifferentialObserver,
    feedbacks::differential::CoverageGuidedDifferentialFeedback,
    coverage::instrumentation::DifferentialAnalyzer,
    stages::hot_reload::HotReloadStage,
};

use libafl::{
    corpus::{Corpus, InMemoryCorpus, OnDiskCorpus},
    events::SimpleEventManager,
    feedback_or, feedback_or_fast,
    feedbacks::CrashFeedback,
    fuzzer::{Fuzzer, StdFuzzer},
    monitors::{Monitor, MultiMonitor, TuiMonitor},
    mutators::scheduled::StdScheduledMutator,
    observers::{HitcountsMapObserver, StdMapObserver},
    schedulers::QueueScheduler,
    stages::mutational::StdMutationalStage,
    state::{HasCorpus, StdState},
    Error as LibAflError,
};
use libafl_bolts::{rands::StdRand, tuples::tuple_list};

use memmap2::MmapMut;
use std::{path::PathBuf, process, io::IsTerminal, time::Duration};
use typed_builder::TypedBuilder;

#[derive(TypedBuilder)]
pub struct Runner<'a> {
    config: &'a FuzzerConfig,
}

impl<'a> Runner<'a> {
    // Add a constructor if builder is not used
    pub fn new(config: &'a FuzzerConfig) -> Self {
        Self { config }
    }
    
    pub fn run_fuzzer(&mut self, target_pair: TargetPair) -> Result<(), LibAflError> {
        // This block is for DEBUG builds only (`cargo run`)
        #[cfg(debug_assertions)]
        {
            println!("Debug mode: Using simple text monitor.");
            let monitor = MultiMonitor::new(|s| println!("{s}"));
            self.run_fuzzer_impl(monitor, target_pair)
        }

        // This block is for RELEASE builds only (`cargo run --release`)
        #[cfg(not(debug_assertions))]
        {
            if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                println!("Release mode (TTY detected): Using TUI monitor.");
                let monitor = TuiMonitor::builder()
                    .title("ChainDelta")
                    .version("0.2.0")
                    .enhanced_graphics(true)
                    .build();
                self.run_fuzzer_impl(monitor, target_pair)
            } else {
                println!("Release mode (No TTY): Using simple text monitor.");
                let monitor = MultiMonitor::new(|s| println!("{s}"));
                self.run_fuzzer_impl(monitor, target_pair)
            }
        }
    }


    pub fn run_fuzzer_impl<M>(&mut self, monitor: M, target_pair: TargetPair) -> Result<(), LibAflError>
    where
        M: Monitor,
    {
        let mut mgr = SimpleEventManager::new(monitor);
        
        // Map LibAFL observers to EXISTING coverage files
        let (mut coverage_map_mem_before, _file_handle_before) = 
            Self::map_existing_coverage_file(&target_pair.before_coverage_path)?;
        let (mut coverage_map_mem_after, _file_handle_after) = 
            Self::map_existing_coverage_file(&target_pair.after_coverage_path)?;

        // Load differential analyzer with call graph integration
        log::info!("Loading differential analyzer with call graph data...");
        let after_analyzer = DifferentialAnalyzer::load(
            &PathBuf::from("instrumented_target_data/coverage_mapping_before.json"),
            &PathBuf::from("instrumented_target_data/coverage_mapping_after.json"),
            self.config.get_callgraph_path(),
        ).unwrap_or_else(|e| {
            log::warn!("Failed to load differential analyzer: {}. Using empty analyzer.", e);
            DifferentialAnalyzer::empty()
        });

        // Create LibAFL observers that read from SAME files as target processes
        let coverage_map_observer_before = unsafe {
            HitcountsMapObserver::new(StdMapObserver::new(
                "coverage_before", 
                &mut coverage_map_mem_before[..SHMEM_SIZE]
            ))
        };
        let coverage_map_observer_after = unsafe {
            HitcountsMapObserver::new(StdMapObserver::new(
                "coverage_after", 
                &mut coverage_map_mem_after[..SHMEM_SIZE]
            ))
        };

        // Create differential observer with analyzer
        let differential_observer = CoverageDifferentialObserver::new(
            "differential".to_string(),
            Some(after_analyzer.clone()),
        );
        
        // Log target functions for visibility
        if let Some(analyzer) = differential_observer.get_analyzer() {
            let target_functions = analyzer.get_target_functions();
            log::info!("Targeting {} changed functions: {:?}", target_functions.len(), target_functions);
        }

        // Create differential feedback
        let differential_feedback = CoverageGuidedDifferentialFeedback::new("differential".to_string());

        // Initialize coverage snapshot with output directory
        differential_feedback.init_snapshot(
            self.config.get_output_dir().to_str().unwrap_or("results")
        );

        let mut feedback = feedback_or!(
            differential_feedback
        );
        let observers = tuple_list!(coverage_map_observer_before, coverage_map_observer_after, differential_observer);
        let mut objective = feedback_or_fast!(CrashFeedback::new());

        // State
        let solutions = InMemoryCorpus::new();
        #[cfg(debug_assertions)]
        let mut state = {
            // In DEBUG mode, we store the corpus on disk for easy inspection.
            log::info!("Fuzzer running in DEBUG mode: Storing corpus on disk.");
            StdState::new(
                StdRand::with_seed(0),
                OnDiskCorpus::new(self.config.get_output_dir().join("corpus")).unwrap(),
                solutions,
                &mut feedback,
                &mut objective,
            ).expect("Failed to create state")
        };

        #[cfg(not(debug_assertions))]
        let mut state = {
            // In RELEASE mode, we store the corpus in memory for maximum performance.
            log::info!("Fuzzer running in RELEASE mode: Storing corpus in memory.");
            StdState::new(
                StdRand::with_seed(0),
                InMemoryCorpus::new(),
                solutions,
                &mut feedback,
                &mut objective,
            )
            .expect("Failed to create state")
        };

        // Scheduler, Mutator, Stage
        let scheduler = QueueScheduler::new();
        let mutator = StdScheduledMutator::new(tuple_list!(JsonRpcMutator::default()));

        // Create hot-reload stage - checks corpus/hot_reload every 30 seconds
        let hot_reload_dir = self.config.get_corpus_dir().join("hot_reload");
        let hot_reload_stage = HotReloadStage::new(
            hot_reload_dir,
            Duration::from_secs(30),
        );

        // Stage pipeline: hot-reload → mutation
        // Hot-reload runs first to inject agent-generated seeds
        // Seeds go through normal pipeline: execution → observation → feedback evaluation
        let mut stages = tuple_list!(
            hot_reload_stage,
            StdMutationalStage::new(mutator)
        );

        // Fuzzer & Executor
        let mut fuzzer = StdFuzzer::new(scheduler, feedback, objective);

        // Create target executors with exact coverage file paths
        let before_executor = TargetExecutor::new_with_coverage_path(
            target_pair.before_rpc.clone(), 
            "before".to_string(), 
            target_pair.before_coverage_path.clone()
        );
        let after_executor = TargetExecutor::new_with_coverage_path(
            target_pair.after_rpc.clone(), 
            "after".to_string(), 
            target_pair.after_coverage_path.clone()
        );

        let mut executor = HttpExecutor::new(
            observers,
            before_executor,
            after_executor,
            self.config.get_timeout_duration(),
            self.config.clone(),
        ).expect("Failed to create HttpExecutor");
    
        // Initial Corpus - Force load bypassing feedback evaluation
        if state.must_load_initial_inputs() {
            let corpus_dir = self.config.get_corpus_dir().clone();
            state
                .load_initial_inputs_forced(&mut fuzzer, &mut executor, &mut mgr, &[corpus_dir.clone()])
                .unwrap_or_else(|err| {
                    log::error!("[-] Failed to force load initial corpus at {:?}: {}", &corpus_dir, err);
                    process::exit(1);
                });
            log::info!("[+] We force-imported {} inputs from disk.", state.corpus().count());
        }
    
        // Fuzzing Loop
        log::info!("[*] Starting fuzzing loop...");
        match fuzzer.fuzz_loop(&mut stages, &mut executor, &mut state, &mut mgr) {
            Ok(_) => log::info!("[*] Fuzzing loop finished."),
            Err(LibAflError::ShuttingDown) => log::info!("[*] Fuzzing loop shutting down."),
            Err(e) => {
                log::error!("[!] Fuzzing loop failed: {:?}", e);
                return Err(e);
            }
        }
    
        // Cleanup coverage files at the end
        log::info!("Cleaning up coverage files...");
        if let Err(e) = std::fs::remove_file(&target_pair.before_coverage_path) {
            log::warn!("Failed to cleanup before coverage file: {}", e);
        }
        if let Err(e) = std::fs::remove_file(&target_pair.after_coverage_path) {
            log::warn!("Failed to cleanup after coverage file: {}", e);
        }
        Ok(())
    }


    fn map_existing_coverage_file(coverage_path: &PathBuf) -> Result<(MmapMut, std::fs::File), LibAflError> {
        // Open EXISTING file created by target manager
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(coverage_path)
            .map_err(|e| LibAflError::illegal_state(format!("Failed to open coverage file {:?}: {}", coverage_path, e)))?;
        
        // Memory map the existing file
        let mmap = unsafe {
            MmapMut::map_mut(&file)
                .map_err(|e| LibAflError::illegal_state(format!("Failed to mmap coverage file {:?}: {}", coverage_path, e)))?
        };
        
        if mmap.len() < SHMEM_SIZE {
            return Err(LibAflError::illegal_state(format!(
                "Coverage file {:?} too small: {} < {}", 
                coverage_path, mmap.len(), SHMEM_SIZE
            )));
        }
        
        log::info!("Mapped existing coverage file: {:?} ({} bytes)", coverage_path, mmap.len());
        Ok((mmap, file))
    }
}