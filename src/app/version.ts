const rawVersion =
  typeof __APP_VERSION__ === 'string' ? __APP_VERSION__.trim() : '';

/**
 * Application version injected from package.json via Vite `define` (`__APP_VERSION__`),
 * with a safe fallback when evaluated outside Vite/Vitest bundling.
 */
export const APP_VERSION = rawVersion.length > 0 ? rawVersion : '0.3.0';
