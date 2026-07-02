# ChainDelta Main Entry Point
# Enhanced ethereum-package with automatic ChainDelta support

# Import original ethereum-package functionality
ethereum_main = import_module("./ethereum_main.star")

# ChainDelta-specific modules
participant_augmentor = import_module("./src/chaindelta/participant_augmentor.star")

def run(plan, args={}):
    """
    ChainDelta differential fuzzing entry point
    
    Uses standard ethereum-package format and automatically detects
    ChainDelta images to enable coverage instrumentation.
    
    Args:
        args: Standard ethereum-package configuration with participants array
    """
    
    plan.print("🔍 ChainDelta Ethereum Package Starting...")
    
    # Check if any participants use ChainDelta images
    has_chaindelta_images = False
    for participant in args.get("participants", []):
        if "chaindelta/" in participant.get("el_image", ""):
            has_chaindelta_images = True
            break
    
    if has_chaindelta_images:
        plan.print("🔧 Detected ChainDelta images - enhancing participants with coverage support")
        
        # Get coverage directory from chaindelta_params (injected by KurtosisManager)
        chaindelta_params = args.get("chaindelta_params", {})
        host_coverage_dir = chaindelta_params.get("coverage_dir", "")
        
        if not host_coverage_dir:
            # Fallback to default pattern if not provided (for backwards compatibility)
            enclave_name = chaindelta_params.get("enclave_name", "chaindelta-default")
            host_coverage_dir = "./coverage_{}".format(enclave_name)
        else:
            # Convert absolute path to relative path for Kurtosis
            if host_coverage_dir.startswith("./chaindelta-ethereum-package/"):
                host_coverage_dir = host_coverage_dir[len("./chaindelta-ethereum-package/"):]
            elif host_coverage_dir.startswith("/"):
                # Absolute paths not supported, need to make it relative to package
                plan.print("⚠️ Converting absolute path to relative path for Kurtosis compatibility")
                host_coverage_dir = "./" + host_coverage_dir.split("/")[-1]
        
        plan.print("📁 Using coverage directory: {}".format(host_coverage_dir))
        
        # Upload coverage directory as Files artifact for mounting
        enclave_name = chaindelta_params.get("enclave_name", "chaindelta-default")
        coverage_artifact = plan.upload_files(src=host_coverage_dir, name="coverage_{}".format(enclave_name))
        
        # Augment participants with coverage artifact mounting
        enhanced_participants = participant_augmentor.augment_participants_with_coverage(
            args["participants"], 
            coverage_artifact
        )
        
        # Create enhanced args for ethereum-package (exclude chaindelta_params)
        ethereum_args = {k: v for k, v in args.items() if k != "chaindelta_params"}
        ethereum_args["participants"] = enhanced_participants
    else:
        plan.print("📋 No ChainDelta images detected - running standard ethereum-package")
        ethereum_args = args
    
    plan.print("🚀 Launching ethereum-package...")
    ethereum_result = ethereum_main.run(plan, ethereum_args)
    
    if has_chaindelta_images:
        plan.print("✅ ChainDelta-enhanced network ready for differential fuzzing!")
    
    return ethereum_result