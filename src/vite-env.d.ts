/// <reference types="vite/client" />

declare const __APP_VERSION__: string | undefined;

declare const __dirname: string;

declare module 'node:fs' {
  export function readFileSync(path: string | URL, encoding: 'utf-8' | 'utf8'): string;
}

declare module 'fs' {
  export function readFileSync(path: string | URL, encoding: 'utf-8' | 'utf8'): string;
}

declare module 'node:path' {
  export function resolve(...paths: string[]): string;
}

declare module 'path' {
  export function resolve(...paths: string[]): string;
}
