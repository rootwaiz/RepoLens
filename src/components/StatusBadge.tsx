import { GitBranch, GitCommitHorizontal, Globe, Tag } from 'lucide-react';
import type { HeadState, ReferenceDecoration } from '../types/repository';

export function HeadBadge({ head }: { head: HeadState }) {
  if (head.kind === 'attached') {
    return (
      <span className="badge badge-head" title={`HEAD -> ${head.fullName} (${head.oid})`}>
        <GitBranch size={12} aria-hidden="true" />
        <span>HEAD: {head.shorthand}</span>
      </span>
    );
  }

  if (head.kind === 'detached') {
    return (
      <span className="badge badge-warn" title={`Detached HEAD at ${head.oid}`}>
        <GitCommitHorizontal size={12} aria-hidden="true" />
        <span>Detached @ {head.oid.slice(0, 7)}</span>
      </span>
    );
  }

  return (
    <span className="badge badge-warn" title="Repository has no commits yet">
      <GitBranch size={12} aria-hidden="true" />
      <span>Unborn: {head.branchName ?? 'HEAD'}</span>
    </span>
  );
}

export function DecorationBadge({ decoration }: { decoration: ReferenceDecoration }) {
  if (decoration.kind === 'localBranch') {
    return (
      <span
        className={decoration.isHead ? 'badge badge-head' : 'badge badge-local'}
        title={decoration.fullName}
      >
        <GitBranch size={11} aria-hidden="true" />
        <span>{decoration.isHead ? `HEAD -> ${decoration.name}` : decoration.name}</span>
      </span>
    );
  }

  if (decoration.kind === 'remoteBranch') {
    return (
      <span className="badge badge-remote" title={decoration.fullName}>
        <Globe size={11} aria-hidden="true" />
        <span>{decoration.name}</span>
      </span>
    );
  }

  return (
    <span className="badge badge-tag" title={decoration.fullName}>
      <Tag size={11} aria-hidden="true" />
      <span>{decoration.name}</span>
    </span>
  );
}
