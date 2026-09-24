import type { ThemeManifest } from "../types";

export default {
  id: "neo",
  name: { es: "Neo", en: "Neo" },
  tagline: {
    es: "Moderno, denso y rápido; se tiñe con cada canción.",
    en: "Modern, dense and fast; tinted by every song.",
  },
  shell: "classic",
  shellOptions: {},
  colorScheme: "dark",
  rowHeight: 52,
  motion: "subtle",
  effects: "none",
  wantsLevels: false,
  wantsPalette: true,
  voice: null,
} satisfies ThemeManifest;
