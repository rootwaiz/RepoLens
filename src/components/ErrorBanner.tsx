import { AlertTriangle, X } from 'lucide-react';
import type { AppError } from '../types/repository';

interface ErrorBannerProps {
  error: AppError;
  onDismiss?: () => void;
}

export function ErrorBanner({ error, onDismiss }: ErrorBannerProps) {
  return (
    <div className="banner banner-error" role="alert">
      <div className="banner-content">
        <AlertTriangle size={16} aria-hidden="true" style={{ flexShrink: 0, marginTop: 2 }} />
        <div>
          <span className="banner-code">{error.code}</span>
          <span>{error.message}</span>
        </div>
      </div>
      {onDismiss ? (
        <button
          type="button"
          className="btn btn-ghost"
          aria-label="Dismiss error"
          onClick={onDismiss}
          style={{ minHeight: 24, padding: '2px 6px' }}
        >
          <X size={14} aria-hidden="true" />
        </button>
      ) : null}
    </div>
  );
}
