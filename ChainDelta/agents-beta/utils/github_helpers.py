"""
GitHub helper utilities for fetching PR diff and vulnerable code.

Direct GitHub API implementation without legacy dependencies.
"""

import os
import re
import subprocess
import shutil
from pathlib import Path
from typing import Dict, Any, Tuple
import logging

from github import Github
from github.GithubException import GithubException

logger = logging.getLogger(__name__)


def _get_github_client() -> Github:
    """Get GitHub client with token from environment."""
    token = os.getenv('GITHUB_TOKEN')
    return Github(token) if token else Github()


def _parse_pr_url(pr_url: str) -> Tuple[str, str, str]:
    """
    Parse GitHub PR URL.

    Args:
        pr_url: GitHub PR URL

    Returns:
        (owner, repo, pr_number)
    """
    pattern = r'github\.com/([^/]+)/([^/]+)/pull/(\d+)'
    match = re.search(pattern, pr_url)
    if not match:
        raise ValueError(f"Invalid GitHub PR URL: {pr_url}")
    return match.groups()


async def fetch_pr_diff(pr_url: str) -> str:
    """
    Fetch raw patch diff from GitHub PR.

    Args:
        pr_url: GitHub PR URL

    Returns:
        Raw diff patch text
    """
    try:
        github = _get_github_client()
        owner, repo, pr_num = _parse_pr_url(pr_url)

        repo_obj = github.get_repo(f"{owner}/{repo}")
        pr = repo_obj.get_pull(int(pr_num))

        # Combine all file patches
        patches = []
        for file in pr.get_files():
            if hasattr(file, 'patch') and file.patch:
                patches.append(f"--- a/{file.filename}")
                patches.append(f"+++ b/{file.filename}")
                patches.append(file.patch)
                patches.append("")

        return "\n".join(patches)

    except GithubException as e:
        raise ValueError(f"Failed to fetch PR diff: {str(e)}")


async def fetch_and_save_vulnerable_code(
    pr_url: str,
    output_dir: Path,
) -> Dict[str, Any]:
    """
    Clone the full repository at the vulnerable (base) commit from the PR.

    This provides the agent with complete codebase context for analysis.

    For merged PRs, uses the merge commit's parent (the actual "before" state).
    For unmerged PRs, uses the PR's base commit.

    Args:
        pr_url: GitHub PR URL
        output_dir: Directory to clone the repository to

    Returns:
        Dict with commit_sha, repo_info
    """
    try:
        github = _get_github_client()
        owner, repo, pr_num = _parse_pr_url(pr_url)

        repo_obj = github.get_repo(f"{owner}/{repo}")
        pr = repo_obj.get_pull(int(pr_num))

        # Determine the correct commit to checkout
        if pr.merged:
            # For merged PRs, get the merge commit's parent
            # This is the actual "before" state (master before merge)
            merge_commit_sha = pr.merge_commit_sha
            if merge_commit_sha:
                merge_commit = repo_obj.get_commit(merge_commit_sha)
                # Get first parent (the "before" state)
                if merge_commit.parents:
                    base_sha = merge_commit.parents[0].sha
                    logger.info(f"Using merge commit parent {base_sha[:8]} (PR #{pr_num} is merged)")
                else:
                    # Fallback to base.sha if no parents
                    base_sha = pr.base.sha
                    logger.warning(f"Merge commit has no parents, using base SHA {base_sha[:8]}")
            else:
                # Fallback to base.sha if no merge commit
                base_sha = pr.base.sha
                logger.warning(f"No merge commit found, using base SHA {base_sha[:8]}")
        else:
            # For unmerged PRs, use the PR's base commit
            base_sha = pr.base.sha
            logger.info(f"Using base commit {base_sha[:8]} (PR #{pr_num} not merged)")

        base_ref = pr.base.ref

        logger.info(f"Cloning {owner}/{repo} at commit {base_sha[:8]} (PR #{pr_num}: {pr.title})")

        # Remove output directory if it exists
        if output_dir.exists():
            shutil.rmtree(output_dir)

        # Clone the full repository
        clone_url = f"https://github.com/{owner}/{repo}.git"
        result = subprocess.run(
            ["git", "clone", clone_url, str(output_dir)],
            capture_output=True,
            text=True,
            timeout=600  # 10 minute timeout for full clone
        )

        if result.returncode != 0:
            raise RuntimeError(f"Failed to clone repository: {result.stderr}")

        # Checkout the specific commit
        subprocess.run(
            ["git", "checkout", base_sha],
            cwd=output_dir,
            capture_output=True,
            text=True,
            check=True
        )

        # Get repository info
        repo_info = {
            "owner": owner,
            "repo": repo,
            "commit_sha": base_sha,
            "branch": base_ref,
            "pr_number": pr_num,
            "pr_title": pr.title,
        }

        logger.info(f"Repository cloned successfully")
        logger.info(f"  Commit: {base_sha}")
        logger.info(f"  Branch: {base_ref}")
        logger.info(f"  Output: {output_dir}")

        return {
            "commit_sha": base_sha,
            "repo_info": repo_info,
        }

    except subprocess.TimeoutExpired:
        raise ValueError("Repository clone timed out after 10 minutes")
    except GithubException as e:
        raise ValueError(f"Failed to fetch PR info: {str(e)}")
    except subprocess.CalledProcessError as e:
        raise ValueError(f"Git command failed: {e}")
    except Exception as e:
        raise ValueError(f"Failed to clone repository: {str(e)}")


def cleanup_vulnerable_code(vulnerable_code_dir: Path) -> None:
    """Remove vulnerable code directory."""
    if vulnerable_code_dir.exists():
        shutil.rmtree(vulnerable_code_dir)
        logger.info(f"Cleaned up: {vulnerable_code_dir}")


__all__ = [
    "fetch_pr_diff",
    "fetch_and_save_vulnerable_code",
    "cleanup_vulnerable_code",
]
