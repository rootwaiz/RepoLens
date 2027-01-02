import { memo, useId, useState, type FormEvent } from 'react';
import { FolderOpen, GitBranch, Trash2 } from 'lucide-react';
import { APP_VERSION } from '../../app/version';
import { ErrorBanner } from '../../components/ErrorBanner';
import type { AppError } from '../../types/repository';
import type { RecentRepositoryItem } from './recentRepositories';

interface WelcomeViewProps {
  recentRepositories: RecentRepositoryItem[];
  isOpening: boolean;
  error: AppError | null;
  onDismissError: () => void;
  onBrowseDirectory: () => void;
  onOpenPath: (path: string) => void;
  onRemoveRecent: (path: string) => void;
}

export const WelcomeView = memo(function WelcomeView({
  recentRepositories,
  isOpening,
  error,
  onDismissError,
  onBrowseDirectory,
  onOpenPath,
  onRemoveRecent,
}: WelcomeViewProps) {
  const [manualPath, setManualPath] = useState('');
  const pathInputId = useId();
  const pathHintId = useId();

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmed = manualPath.trim();
    if (trimmed.length > 0 && !isOpening) {
      onOpenPath(trimmed);
    }
  }

  return (
    <main className="welcome-main" id="main-content" tabIndex={-1}>
      <div className="welcome-container">
        <div className="welcome-hero">
          <div className="welcome-title-row">
            <span className="welcome-logo" aria-hidden="true">
              <GitBranch size={20} />
            </span>
            <div>
              <h1 className="welcome-heading">RepoLens</h1>
              <p className="welcome-tagline">See the history behind your code.</p>
            </div>
            <span
              className="badge"
              aria-label={`Version ${APP_VERSION}`}
              title={`RepoLens v${APP_VERSION}`}
            >
              v{APP_VERSION}
            </span>
          </div>
        </div>

        {error ? <ErrorBanner error={error} onDismiss={onDismissError} /> : null}

        <section className="welcome-panel" aria-label="Open a local repository">
          <div className="welcome-primary-actions">
            <button
              type="button"
              className="btn btn-primary"
              onClick={onBrowseDirectory}
              disabled={isOpening}
            >
              <FolderOpen size={16} aria-hidden="true" />
              <span>{isOpening ? 'Opening repository...' : 'Open Local Repository'}</span>
            </button>
            <span className="welcome-note">Read-only local inspection. No network uploads or Git mutations.</span>
          </div>

          <form className="path-form" onSubmit={handleSubmit}>
            <label htmlFor={pathInputId} className="path-form-label">
              Or enter a repository path
            </label>
            <span id={pathHintId} className="welcome-note">
              Supports standard working trees, bare repositories, and subdirectories inside a repository.
            </span>
            <div className="path-form-row">
              <input
                id={pathInputId}
                type="text"
                className="input"
                value={manualPath}
                onChange={(e) => setManualPath(e.target.value)}
                placeholder="C:\path\to\repository or /path/to/repository"
                aria-describedby={pathHintId}
                disabled={isOpening}
              />
              <button
                type="submit"
                className="btn"
                disabled={isOpening || manualPath.trim().length === 0}
              >
                Open Path
              </button>
            </div>
          </form>
        </section>

        <section className="recent-section" aria-label="Recent repositories">
          <h2 className="section-heading">Recent Repositories</h2>
          {recentRepositories.length === 0 ? (
            <p className="empty-recent">
              No repositories opened yet. Choose a local Git folder above to inspect its branches, tags, and commit history.
            </p>
          ) : (
            <ul className="recent-list">
              {recentRepositories.map((item) => (
                <li key={item.path} className="recent-item">
                  <button
                    type="button"
                    className="recent-open-btn"
                    onClick={() => onOpenPath(item.path)}
                    disabled={isOpening}
                  >
                    <span className="recent-name">{item.name}</span>
                    <span className="recent-path">{item.path}</span>
                  </button>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    aria-label={`Remove ${item.name} from recent repositories`}
                    onClick={() => onRemoveRecent(item.path)}
                    disabled={isOpening}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </main>
  );
});
