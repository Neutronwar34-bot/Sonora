import type { ThemeManifest } from "../types";

export default {
  id: "_template",
  name: { es: "Plantilla", en: "Template" },
  tagline: { es: "Punto de partida para temas nuevos.", en: "Starting point for new themes." },
  shell: "classic",
  shellOptions: {},
  colorScheme: "light",
  rowHeight: 48,
  motion: "subtle",
  effects: "none",
  wantsLevels: false,
  wantsPalette: false,
  voice: null,
} satisfies ThemeManifest;
