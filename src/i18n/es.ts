// Spanish (default). This file defines the set of valid keys.
const es = {
  "app.name": "Sonora",
  "nav.main": "Navegación principal",
  "nav.home": "Inicio",
  "nav.search": "Buscar",
  "nav.library": "Biblioteca",
  "nav.liked": "Me gusta",
  "nav.downloads": "Descargas",
  "nav.history": "Historial",
  "nav.explore": "Explorar",
  "nav.sync": "Sincronizar",
  "nav.stats": "Estadísticas",
  "nav.settings": "Ajustes",
  "nav.nowPlaying": "Ahora suena",
  "view.artist": "Artista",
  "view.album": "Álbum",
  "view.playlist": "Playlist",
  "view.notFound": "Página no encontrada",
  "player.region": "Reproductor",
  "player.nothing": "Nada sonando",
  "settings.language": "Idioma de la interfaz",
  "settings.language.system": "Según el sistema",
  "settings.language.es": "Español",
  "settings.language.en": "English",
  "search.placeholder": "¿Qué quieres escuchar?",
  "search.resultsFor": "Resultados para «{query}»",
} as const;

export type MessageKey = keyof typeof es;
export type Messages = Record<MessageKey, string>;

export default es satisfies Messages;
