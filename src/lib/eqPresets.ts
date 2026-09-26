// Equalizer presets (dB per band: 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz).
import type { MessageKey } from "../i18n";

export const EQ_FREQUENCIES = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

export interface EqPreset {
  id: string;
  label: MessageKey;
  bands: number[];
}

export const EQ_PRESETS: EqPreset[] = [
  { id: "flat", label: "eq.preset.flat", bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
  { id: "bass", label: "eq.preset.bass", bands: [6, 5, 4, 2, 0, 0, 0, 0, 0, 0] },
  { id: "treble", label: "eq.preset.treble", bands: [0, 0, 0, 0, 0, 1, 2, 4, 5, 6] },
  { id: "vocal", label: "eq.preset.vocal", bands: [-2, -2, -1, 1, 3, 4, 3, 1, 0, -1] },
  { id: "rock", label: "eq.preset.rock", bands: [5, 4, 2, -1, -2, -1, 2, 3, 4, 4] },
  { id: "pop", label: "eq.preset.pop", bands: [-1, 1, 3, 4, 3, 0, -1, -1, 1, 2] },
  { id: "electronic", label: "eq.preset.electronic", bands: [5, 4, 1, 0, -2, 1, 0, 2, 4, 5] },
  { id: "classical", label: "eq.preset.classical", bands: [4, 3, 2, 1, -1, -1, 0, 2, 3, 4] },
  { id: "jazz", label: "eq.preset.jazz", bands: [3, 2, 1, 2, -1, -1, 0, 1, 2, 3] },
  { id: "acoustic", label: "eq.preset.acoustic", bands: [4, 3, 2, 1, 1, 1, 2, 2, 2, 1] },
  { id: "loudness", label: "eq.preset.loudness", bands: [6, 4, 0, 0, -2, 0, -1, 0, 4, 2] },
];
