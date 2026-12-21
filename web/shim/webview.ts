// Stand-in for `@tauri-apps/api/webview` (only its type is used by the bindings).
export type Webview = {
  listen: (...a: unknown[]) => Promise<() => void>;
  once: (...a: unknown[]) => Promise<() => void>;
  emit: (...a: unknown[]) => Promise<void>;
};
