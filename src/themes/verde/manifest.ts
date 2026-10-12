import type { ThemeManifest } from "../types";

export default {
  id: "verde",
  name: { es: "Verde", en: "Verde" },
  tagline: {
    es: "Como Spotify: negro, grises y verde, en paneles redondeados. Ligero.",
    en: "Like Spotify: black, greys and green, in rounded panels. Light.",
  },
  shell: "classic",
  shellOptions: {},
  colorScheme: "dark",
  rowHeight: 56,
  motion: "subtle",
  // System fonts and no blur: nothing extra to load or paint.
  effects: "none",
  wantsLevels: false,
  // The accent stays green (the palette would tint it with each cover).
  wantsPalette: false,
  voice: null,
  preview: { bg: "#121212", fg: "#ffffff", accent: "#1ed760" },
} satisfies ThemeManifest;
