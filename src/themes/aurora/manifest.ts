import type { ThemeManifest } from "../types";

export default {
  id: "aurora",
  name: { es: "Aurora", en: "Aurora" },
  tagline: {
    es: "Vidrio esmerilado sobre una aurora que nace de la portada que suena.",
    en: "Frosted glass over an aurora born from the cover that is playing.",
  },
  shell: "classic",
  shellOptions: {},
  colorScheme: "dark",
  rowHeight: 56,
  motion: "subtle",
  effects: "heavy",
  wantsLevels: false,
  wantsPalette: true,
  components: () => import("./components"),
  preview: { bg: "#0A0C14", fg: "#F5F7FF", accent: "#7C8CFF" },
  voice: null,
} satisfies ThemeManifest;
