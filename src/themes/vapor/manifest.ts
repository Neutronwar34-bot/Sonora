import type { ThemeManifest } from "../types";

export default {
  id: "vapor",
  name: { es: "Vaporwave", en: "Vaporwave" },
  tagline: {
    es: "Atardecer digital eterno: paneles flotantes pastel, rejilla infinita y modo vapor a 0,80×.",
    en: "An endless digital sunset: floating pastel panels, an infinite grid and 0.80× vapor mode.",
  },
  shell: "windows",
  shellOptions: { chrome: "floating", taskbar: false },
  colorScheme: "dark",
  rowHeight: 52,
  motion: "slow",
  effects: "light",
  wantsLevels: false,
  wantsPalette: false,
  features: ["vaporMode"],
  components: () => import("./components"),
  preview: { bg: "#2B1B4A", fg: "#FFF6FD", accent: "#FF71CE" },
  voice: {
    es: {
      "home.emptyTitle": "Aquí no hay nada todavía.",
      "home.emptyMessage": "Busca algo y déjate llevar.",
      "errors.loadTitle": "Señal perdida.",
      "errors.loadMessage": "Tus descargas siguen sonando.",
      "errors.searchTitle": "Señal perdida.",
      "errors.searchMessage": "Tus descargas siguen sonando.",
    },
    en: {
      "home.emptyTitle": "Nothing here yet.",
      "home.emptyMessage": "Search for something and drift away.",
      "errors.loadTitle": "Signal lost.",
      "errors.loadMessage": "Your downloads still play.",
      "errors.searchTitle": "Signal lost.",
      "errors.searchMessage": "Your downloads still play.",
    },
  },
} satisfies ThemeManifest;
