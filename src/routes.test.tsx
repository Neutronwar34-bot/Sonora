import { createMemoryHistory, MemoryRouter } from "@solidjs/router";
import { render, screen } from "@solidjs/testing-library";
import { describe, expect, it } from "vitest";
import { routes } from "./routes";

const paths: [string, string][] = [
  ["/", "Inicio"],
  ["/search?q=a&f=songs", "Buscar"],
  ["/artist/UC123", "Artista"],
  ["/album/MPREb_1", "Álbum"],
  ["/playlist/PL1", "Playlist"],
  ["/library", "Biblioteca"],
  ["/liked", "Me gusta"],
  ["/downloads", "Descargas"],
  ["/history", "Historial"],
  ["/explore", "Explorar"],
  ["/stats", "Estadísticas"],
  ["/sync", "Sincronizar"],
  ["/settings/appearance", "Ajustes"],
  ["/now-playing", "Ahora suena"],
  ["/does-not-exist", "Página no encontrada"],
];

describe("routes", () => {
  it.each(paths)("%s renders its view title", async (path, title) => {
    const history = createMemoryHistory();
    history.set({ value: path });
    render(() => <MemoryRouter history={history}>{routes}</MemoryRouter>);
    expect(
      await screen.findByRole("heading", { level: 1, name: title }, { timeout: 5000 }),
    ).toBeTruthy();
  });
});
