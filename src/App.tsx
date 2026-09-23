import { invoke } from "@tauri-apps/api/core";
import { onMount } from "solid-js";

function App() {
  onMount(() => {
    // Two frames: the first schedules paint, the second runs after it.
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        void invoke("app_ready");
      }),
    );
  });

  return (
    <main>
      <h1>Sonora</h1>
    </main>
  );
}

export default App;
