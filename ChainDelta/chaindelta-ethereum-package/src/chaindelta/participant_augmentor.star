# Participant Augmentation for ChainDelta Coverage Support
# Enhances standard ethereum-package participants with coverage instrumentation

def augment_participants_with_coverage(participants, coverage_artifact):
    """
    Add coverage support to participants with ChainDelta images using coverage artifact
    
    Args:
        participants: List of participant configurations
        coverage_artifact: Files artifact containing coverage files (created by KurtosisManager)
    """
    
    enhanced_participants = []
    chaindelta_target_count = 0
    
    for participant in participants:
        enhanced_participant = dict(participant)
        el_image = participant.get("el_image", "")
        
        # Detect ChainDelta images by name pattern
        if "chaindelta/" in el_image:
            target_type = detect_target_type(el_image)
            chaindelta_target_count += 1
            
            # Add coverage environment variables pointing to container mount paths
            enhanced_participant["el_extra_env_vars"] = participant.get("el_extra_env_vars", {})
            enhanced_participant["el_extra_env_vars"].update({
                "COVERAGE_MMAP_FILE": "/tmp/coverage/{}.mmap".format(target_type),
                "COVERAGE_SHM_SIZE": "65536",  # Use consistent size with SHMEM_SIZE
                "CHAINDELTA_INSTRUMENTATION": "enabled",
                "CHAINDELTA_TARGET": target_type
            })
            
            # Add ChainDelta labels for service discovery
            enhanced_participant["el_extra_labels"] = participant.get("el_extra_labels", {})
            enhanced_participant["el_extra_labels"].update({
                "chaindelta.target": target_type,
                "chaindelta.instrumented": "true"
            })
            
            # Mount coverage artifact containing coverage files
            enhanced_participant["el_extra_mounts"] = participant.get("el_extra_mounts", {})
            enhanced_participant["el_extra_mounts"].update({
                "/tmp/coverage": coverage_artifact  # Files artifact mount
            })
        
        enhanced_participants.append(enhanced_participant)
    
    return enhanced_participants

def detect_target_type(el_image):
    """Detect if image is before/after patch based on tag"""
    if ":before" in el_image:
        return "before"
    elif ":after" in el_image:
        return "after"
    else:
        # Try to detect from image name patterns
        if "before" in el_image:
            return "before"
        elif "after" in el_image:
            return "after"
        else:
            # Default to unknown - will be handled by caller
            return "unknown"

def validate_chaindelta_participants(participants):
    """Validate that we have the required before/after participants"""
    
    before_count = 0
    after_count = 0
    
    for participant in participants:
        el_image = participant.get("el_image", "")
        if "chaindelta/" in el_image:
            target_type = detect_target_type(el_image)
            if target_type == "before":
                before_count += 1
            elif target_type == "after":
                after_count += 1
    
    if before_count == 0 and after_count == 0:
        # No ChainDelta participants - this is fine for standard ethereum-package
        return True
    
    if before_count == 0:
        fail("No 'before' ChainDelta participants found. Need at least one participant with image containing ':before' or 'before'")
    
    if after_count == 0:
        fail("No 'after' ChainDelta participants found. Need at least one participant with image containing ':after' or 'after'")
    
    return True