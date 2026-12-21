// Stand-in for `@tauri-apps/api/window`: a browser tab has no window to drive.
const noop = async () => undefined;

export function getCurrentWindow() {
  return {
    close: noop,
    minimize: noop,
    maximize: noop,
    unmaximize: noop,
    toggleMaximize: noop,
    startDragging: noop,
    setFocus: noop,
    show: noop,
    hide: noop,
    isMaximized: async () => false,
    listen: async () => () => undefined,
    once: async () => () => undefined,
    emit: noop,
  };
}

export type Window = ReturnType<typeof getCurrentWindow>;
