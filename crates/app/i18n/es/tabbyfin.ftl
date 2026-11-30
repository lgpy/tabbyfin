# La interfaz en español de España: una traducción de cada mensaje de `en/tabbyfin.ftl`, con las
# mismas secciones y argumentos.


## browse
home-title = Inicio
home-continue-watching = Seguir viendo
home-next-up = A continuación
home-favorites = Favoritos
home-latest = Novedades en { $library }
home-details = Detalles
library-empty = Tu servidor aún no tiene bibliotecas.
library-title = Bibliotecas
library-count-movies = { $count ->
    [one] { $shown } película
   *[other] { $shown } películas
    }
library-count-shows = { $count ->
    [one] { $shown } serie
   *[other] { $shown } series
    }
library-count-collections = { $count ->
    [one] { $shown } colección
   *[other] { $shown } colecciones
    }
library-count-playlists = { $count ->
    [one] { $shown } lista
   *[other] { $shown } listas
    }
library-count-items = { $count ->
    [one] { $shown } elemento
   *[other] { $shown } elementos
    }
library-sort-name = Nombre
library-sort-added = Fecha de adición
library-sort-released = Fecha de estreno
library-sort-rating = Valoración
library-sort-runtime = Duración
library-sort-random = Aleatorio
library-progress-any = Cualquier progreso
library-progress-unwatched = Sin ver
library-progress-watched = Vistos
library-progress-in-progress = A medias
library-resolution-any = Cualquier resolución
library-filter-sort = Ordenar
library-filter-progress = Progreso
library-filter-rating = Valoración
library-filter-year = Año
library-filter-resolution = Resolución
library-filter-filters = Filtros
library-filter-clear = Quitar filtros
library-filter-values = Géneros y etiquetas
library-filter-order = Orden
library-any-rating = Cualquier valoración
library-any-year = Cualquier año
library-shuffle-again = Volver a mezclar
library-sort-ascending = Orden ascendente
library-sort-descending = Orden descendente
library-jump-to = Ir a { $letter }
library-nothing-matches = Nada coincide con estos filtros.
library-nothing-yet = Aún no hay nada aquí.
library-item-count = { $count ->
    [one] { $count } elemento
   *[other] { $count } elementos
    }
library-values-chosen-items = Elegidos: { $chosen } · { $items }
library-values-chosen = Elegidos: { $chosen }
library-values-none-match = Ningún género ni etiqueta coincide con «{ $search }».
library-values-genres = Géneros
library-values-tags = Etiquetas
library-values-hint-touch = Toca una vez para incluir, dos para excluir, y mantén pulsado para quitar.
library-values-hint-mouse = Haz clic una vez para incluir, dos para excluir, y clic derecho para quitar.
library-values-find = Buscar un género o etiqueta
library-values-not = Sin { $value }
library-values-count = { $count ->
    [one] { $count } filtro
   *[other] { $count } filtros
    }
library-values-two = { $first }, { $second }
library-done = Hecho
library-clear = Quitar
search-title = Buscar
search-type-to-search = Escribe en el cuadro de búsqueda para buscar.
search-no-results = No hay resultados.
search-movies = Películas
search-shows = Series
search-field-hint = Películas, series, episodios, personas
search-recent = Búsquedas recientes
search-recently-added = Añadido recientemente
search-kind-all = Todo
search-kind-titles = Películas y series
search-kind-episodes = Episodios
search-kind-people = Personas
search-clear-recent = Borrar las búsquedas recientes
favorites-films = Películas
favorites-shows = Series
favorites-episodes = Episodios
favorites-see-all = Ver todo
favorites-see-all-films = Ver todas las películas favoritas
favorites-see-all-shows = Ver todas las series favoritas
favorites-see-all-episodes = Ver todos los episodios favoritos
favorites-count-shows = { $count ->
    [one] { $count } serie
   *[other] { $count } series
    }
favorites-empty = Aún no hay nada aquí. Marca una película, serie o episodio como favorito y aparecerá aquí.
item-seasons = Temporadas
item-in-this-collection = En esta colección
item-playlist = Lista de reproducción
item-episodes = Episodios
item-episode-count = { $count ->
    [one] { $count } episodio
   *[other] { $count } episodios
    }
item-season-count = { $count ->
    [one] { $count } temporada
   *[other] { $count } temporadas
    }
item-under-way = { $count } en curso
item-mark-watched = Marcar como visto
item-to-watch = { $count } por ver
item-watched = Visto
item-no-episodes = No hay episodios en esta temporada.
item-chapters = Capítulos
item-cast-and-crew = Reparto y equipo
item-extras = Extras
item-more-like-this = Más como este
item-play = Reproducir
item-play-episode = Reproducir { $episode }
item-play-all = Reproducir todo
item-play-from-beginning = Reproducir desde el principio
item-resume = Reanudar
item-resume-episode = Reanudar { $episode }
item-remove-from-continue = Quitar de Seguir viendo
item-removed-from-continue = «{ $name }» quitado de Seguir viendo
toast-undo = Deshacer
item-resume-from = Reanudar desde { $time }
item-shuffle = Mezclar
item-trailer = Tráiler
item-more = Más
item-favorite = Favorito
item-from-start = Desde el principio
item-add-to-playlist = Añadir a una lista…
item-edit = Editar…
item-delete-playlist = Eliminar lista…
item-version = Versión
item-version-number = Versión { $number }
item-nothing-to-play = No hay nada que reproducir aquí.
item-play-next = Reproducir a continuación
item-play-from-here = Reproducir desde aquí
item-add-to-queue = Añadir a la cola
item-nothing-to-queue = No hay nada que añadir a la cola.
queue-played-next = { $name } se reproducirá a continuación.
queue-added = Se ha añadido { $name } a la cola.
queue-played-next-count = { $count ->
    [one] { $count } elemento de { $name } se reproducirá a continuación.
   *[other] { $count } elementos de { $name } se reproducirán a continuación.
    }
queue-added-count = { $count ->
    [one] Se ha añadido { $count } elemento de { $name } a la cola.
   *[other] Se han añadido { $count } elementos de { $name } a la cola.
    }
item-download = Descargar
item-downloading = Descargando
item-downloaded = Descargado
item-download-all-episodes = Descargar todos los episodios
item-downloading-episodes = { $count ->
    [one] Descargando { $count } episodio
   *[other] Descargando { $count } episodios
    }
item-downloaded-rest = { $count ->
    [one] { $count } episodio descargado. Descargar el resto
   *[other] { $count } episodios descargados. Descargar el resto
    }
item-waiting-to-download = Esperando para descargar. Cancelar descarga
item-waiting = En espera
item-downloading-progress = Descargando, { $progress }. Cancelar descarga
item-downloaded-size = Descargado, { $size }. Quitar descarga
item-download-failed = La descarga ha fallado: { $message } Reintentar descarga
item-retry = Reintentar
item-cancel-download = Cancelar descarga
item-remove-download = Quitar descarga
item-retry-download = Reintentar descarga
item-left = Quedan { $time }
item-runtime-hours-minutes = { $hours } h { $minutes } min
item-runtime-hours = { $hours } h
item-runtime-minutes = { $minutes } min
item-episode-label = T{ $season }:E{ $episode }
item-episode-label-short = E{ $episode }
person-director = Director
person-writer = Guionista
person-producer = Productor
person-guest-star = Artista invitado
person-composer = Compositor
person-conductor = Director de orquesta
person-lyricist = Letrista
person-arranger = Arreglista
person-engineer = Ingeniero
person-mixer = Mezclador
person-remixer = Remezclador
person-creator = Creador
person-artist = Artista
person-album-artist = Artista del álbum
person-author = Autor
person-illustrator = Ilustrador
person-penciller = Dibujante
person-inker = Entintador
person-colorist = Colorista
person-letterer = Rotulista
person-cover-artist = Artista de la portada
person-editor = Montador
person-translator = Traductor
item-less = Menos
item-show-less = Mostrar menos
item-show-more = Mostrar más
item-director = Dirección
item-writers = Guion
item-studio = Estudio
item-playlist-not-yours = Esta lista es de otra persona; no se puede cambiar.
item-ends-at = Termina a las { $time }
item-film-count = { $count ->
    [one] { $count } película
   *[other] { $count } películas
    }
item-facts-genres = Géneros
item-facts-studio = Estudio
item-facts-audio = Audio
item-facts-subtitles = Subtítulos
item-collection = Colección
item-playlist-overline = Lista
person-actor = Actor
person-born = Nacido el { $date }
person-born-in = Nacido el { $date } en { $place }
person-in-library = En tu biblioteca · { $count }
date-format = { $day } de { $month } de { $year }
date-january = enero
date-february = febrero
date-march = marzo
date-april = abril
date-may = mayo
date-june = junio
date-july = julio
date-august = agosto
date-september = septiembre
date-october = octubre
date-november = noviembre
date-december = diciembre
widget-back = Atrás
widget-cancel = Cancelar
widget-retry = Reintentar
widget-scroll-left = Desplazar a la izquierda
widget-scroll-right = Desplazar a la derecha
widget-move-up = Subir (Alt+Arriba)
widget-move-down = Bajar (Alt+Abajo)
widget-remove-from-playlist = Quitar de la lista (Supr)
widget-watched-key = Visto (W)
widget-copy-code = Copiar código
widget-copied = Copiado
widget-error = Error
widget-information = Información
widget-warning = Advertencia
widget-success = Correcto
widget-decrease = Reducir { $label }
widget-increase = Aumentar { $label }
widget-reset = Restablecer { $label }
widget-chapter-number = Capítulo { $number }
widget-unwatched = { $count } sin ver
widget-included = { $label }, incluido
widget-excluded = { $label }, excluido

## player
player-back = Atrás (Esc)
player-starting = Iniciando la reproducción…
player-play = Reproducir (Espacio)
player-pause = Pausa (Espacio)
player-back-seconds = Retroceder { $seconds } s (Izquierda)
player-forward-seconds = Avanzar { $seconds } s (Derecha)
player-mute = Silenciar (M)
player-unmute = Activar sonido (M)
player-fullscreen = Pantalla completa (F)
player-exit-fullscreen = Salir de pantalla completa (F)
player-settings = Ajustes de reproducción
player-subtitles = Subtítulos
player-audio = Audio
player-chapters = Capítulos
player-queue = Cola (Q)
player-queue-empty = No hay nada en la cola después de esto.
player-queue-save = Guardar como lista…
player-seek = Posición
player-volume = Volumen
player-cast = Enviar a una TV
player-cast-to-device = Enviando a { $device }
player-resumed-from = Reanudado desde { $time }
player-start-over = Empezar de nuevo
player-up-next = A continuación
player-play-now = Reproducir ya
player-cancel = Cancelar
player-chapter-number = Capítulo { $number }
player-previous = Anterior (Mayús+P)
player-previous-episode = Episodio anterior (Mayús+P)
player-previous-movie = Película anterior (Mayús+P)
player-next = Siguiente (Mayús+N)
player-next-episode = Episodio siguiente (Mayús+N)
player-next-movie = Película siguiente (Mayús+N)
player-version = Versión
player-version-number = Versión { $number }
player-tab-general = General
player-no-audio-tracks = No hay pistas de audio
player-no-subtitles = No hay subtítulos
player-speed = Velocidad
player-size = Tamaño
player-delay = Retardo
player-aspect = Relación de aspecto
player-aspect-fit = Ajustar
player-aspect-fill = Rellenar
player-aspect-stretch = Estirar
player-deinterlace = Desentrelazar
player-normal-in-syncplay = Normal en SyncPlay
player-badge-syncplay = SyncPlay
player-badge-transcoding = Transcodificando
player-sheet-settings = Ajustes
player-close = Cerrar
player-second-subtitle = Segundo subtítulo
player-subtitles-off = Desactivados
player-track-number = Pista { $index }
player-skip-intro = Saltar intro
player-skip-recap = Saltar resumen
player-skip-preview = Saltar avance
player-skip-ad = Saltar anuncio
player-skip-credits = Saltar créditos
player-skipped-intro = Intro saltada
player-skipped-recap = Resumen saltado
player-skipped-preview = Avance saltado
player-skipped-ad = Anuncio saltado
player-skipped-credits = Créditos saltados
player-undo = Deshacer
player-sleep = Temporizador de apagado
player-sleep-off = Desactivado
player-sleep-left = { $minutes } min
player-sleep-end = Al final
player-sleep-paused = Temporizador de apagado: reproducción en pausa
player-info-title = Información de reproducción
player-info-playing = Reproduciendo
player-info-direct-play = Reproducción directa
player-info-direct-stream = Transmisión directa
player-info-transcoding = Transcodificación
player-info-because = Porque
player-info-container = Contenedor
player-info-video = Vídeo
player-info-resolution = Resolución
player-info-frame-rate = Fotogramas por segundo
player-info-video-bitrate = Tasa de bits del vídeo
player-info-range = Rango
player-info-audio = Audio
player-info-channels = Canales
player-info-audio-bitrate = Tasa de bits del audio
player-info-decoder = Decodificador
player-info-decoder-software = Software
player-info-dropped = Fotogramas perdidos
player-info-buffered = En búfer
player-info-output = Salida
player-info-output-zero-copy = GPU, sin copia
player-info-output-gpu = GPU
player-info-output-software = Software
player-info-output-surface = Superficie propia del reproductor
player-info-fps = { $fps } fps
player-info-seconds = { $seconds } s
player-info-channel-count = { $count ->
    [one] { $count } canal
   *[other] { $count } canales
    }
player-info-reason =
    { $reason ->
        [ContainerNotSupported] El contenedor no es compatible con este reproductor
        [VideoCodecNotSupported] El códec de vídeo no es compatible con este reproductor
        [AudioCodecNotSupported] El códec de audio no es compatible con este reproductor
        [SubtitleCodecNotSupported] El formato de subtítulos no es compatible con este reproductor
        [AudioIsExternal] El audio está en un archivo aparte
        [SecondaryAudioNotSupported] No se admite una segunda pista de audio
        [VideoProfileNotSupported] El perfil del vídeo no es compatible
        [VideoLevelNotSupported] El nivel del vídeo no es compatible
        [VideoResolutionNotSupported] La resolución del vídeo es demasiado alta para este reproductor
        [VideoBitDepthNotSupported] La profundidad de color del vídeo no es compatible
        [VideoFramerateNotSupported] La frecuencia de fotogramas del vídeo no es compatible
        [VideoRangeTypeNotSupported] El formato HDR del vídeo no es compatible
        [VideoCodecTagNotSupported] La etiqueta del códec del vídeo no es compatible
        [RefFramesNotSupported] El vídeo usa demasiados fotogramas de referencia
        [AnamorphicVideoNotSupported] No se admite el vídeo anamórfico
        [InterlacedVideoNotSupported] No se admite el vídeo entrelazado
        [AudioChannelsNotSupported] El audio tiene más canales de los que admite este reproductor
        [AudioProfileNotSupported] El perfil del audio no es compatible
        [AudioSampleRateNotSupported] La frecuencia de muestreo del audio no es compatible
        [AudioBitDepthNotSupported] La profundidad de bits del audio no es compatible
        [ContainerBitrateExceedsLimit] La tasa de bits supera el límite de transmisión
        [VideoBitrateNotSupported] La tasa de bits del vídeo es demasiado alta
        [AudioBitrateNotSupported] La tasa de bits del audio es demasiado alta
        [UnknownVideoStreamInfo] El servidor no ha podido leer los detalles del vídeo
        [UnknownAudioStreamInfo] El servidor no ha podido leer los detalles del audio
        [DirectPlayError] Ha fallado la reproducción directa
        [StreamCountExceedsLimit] El archivo tiene más flujos de los que admite este reproductor
       *[other] { $reason }
    }
player-restarting = El reproductor se ha detenido inesperadamente. Reiniciándolo…
player-reconnecting = Se ha perdido la conexión con el servidor. Reconectando…
player-crashing = El reproductor sigue fallando con este elemento. El registro puede decir por qué.
player-connection-lost = Se ha perdido la conexión con el servidor. Vuelve a intentarlo cuando se recupere.
player-not-streamable = El servidor no puede transmitir este elemento a esta aplicación.
player-server-refused = El servidor no quiere reproducir este elemento ({ $code }).
player-no-media = El servidor no ha devuelto ningún medio reproducible.
player-start-failed = No se ha podido iniciar el reproductor: { $error }
player-mpv-android = mpv no ha podido iniciarse. Elige Media3 como reproductor en Ajustes › Reproducción.
player-mpv-missing-macos = Para reproducir vídeo hace falta libmpv, que no se ha encontrado. Instala mpv con Homebrew (brew install mpv).
player-mpv-missing-windows = Para reproducir vídeo hace falta libmpv, que no se ha encontrado. Falta libmpv-2.dll junto a tabbyfin.exe; vuelve a instalar la aplicación.
player-mpv-missing-windows-dev = Para reproducir vídeo hace falta libmpv, que no se ha encontrado. Falta libmpv-2.dll junto a tabbyfin.exe; ejecuta mise run dev:assets.
player-mpv-missing-linux = Para reproducir vídeo hace falta libmpv, que no se ha encontrado. Instala libmpv (el paquete libmpv2 en Debian y Ubuntu).
player-download-path = La ruta del archivo descargado no es válida: { $path }
player-stream-open-failed = El reproductor no ha podido abrir la transmisión: { $error }
player-play-failed = El reproductor no ha podido reproducir este archivo: { $error }

## settings
settings-title = Ajustes
settings-store-device = Este dispositivo
settings-store-integrations = Integraciones
settings-store-server = Servidor de Jellyfin
settings-section-appearance = Apariencia
settings-section-appearance-summary = Tema, tamaño del texto, animaciones e idioma
settings-section-playback = Reproducción
settings-section-playback-summary = Episodio siguiente, intros, calidad y el reproductor
settings-section-track-languages = Idiomas de reproducción
settings-section-track-languages-summary = Idiomas que conoces y pistas predeterminadas de películas, series y anime
settings-section-audio = Audio
settings-section-audio-summary = Dispositivo de salida, canales, paso directo
settings-section-subtitles = Subtítulos
settings-section-subtitles-summary = Color, estilo y tamaño
settings-section-downloads = Descargas
settings-section-downloads-summary = Solo con wifi, y dónde se guardan
settings-section-storage = Almacenamiento
settings-section-storage-summary = Caché de imágenes y registros
settings-section-about = Acerca de
settings-section-about-summary = Versión y actualizaciones
settings-section-subtitle-sync = Sincronización de subtítulos
settings-section-subtitle-sync-summary = Estado del plugin y opciones de sincronización
settings-section-intro-skipper = Intro Skipper
settings-section-intro-skipper-summary = Estado del plugin y opciones de salto
settings-section-account = Cuenta
settings-section-account-summary = Quién ha iniciado sesión, y el servidor
settings-section-languages = Idiomas
settings-section-languages-summary = Pistas de audio y subtítulos
settings-section-home = Inicio
settings-section-home-summary = Qué muestran las filas de Inicio
settings-language = Idioma
settings-language-description = El idioma de la aplicación. Se aplica al momento.
settings-language-unset = el idioma del sistema
settings-language-system = Seguir el sistema ({ $language })
settings-theme = Tema
settings-theme-description = Oscuro, claro o el esquema de colores del escritorio. Se aplica al momento.
settings-theme-unset = oscuro
settings-theme-system = Seguir el sistema
settings-theme-light = Claro
settings-theme-dark = Oscuro
settings-text-size = Tamaño del texto
settings-text-size-description = Escala el texto y los controles de la aplicación, no su disposición. Se aplica al momento.
settings-text-size-unset = el tamaño del texto del sistema
settings-text-size-system = Seguir el sistema ({ $scale } %)
settings-animations = Animaciones
settings-animations-description = Animaciones y desplazamiento suave. Se aplica al momento.
settings-animations-unset = activadas
settings-spoilers = Protección contra spoilers
settings-spoilers-description = Oculta las imágenes y las sinopsis de los episodios que aún no has visto. Se aplica al momento.
settings-spoilers-unset = desactivada
settings-tracks-note = Configura los idiomas de audio y subtítulos de este dispositivo en Idiomas de reproducción.
settings-known-languages = Idiomas que conoces
settings-known-languages-description = Elige los idiomas que conoces. Los idiomas marcados aparecen primero en los selectores de idioma de las pistas.
settings-known-languages-choose = Elegir idiomas
settings-track-languages-note = Estas opciones se aplican al iniciar la reproducción en este dispositivo y prevalecen sobre las pistas recordadas o predeterminadas de Jellyfin. Cada fila combina los valores de audio y subtítulos de un tipo de título: ábrela y usa el botón Audio o Subtítulos de un idioma. Original es el idioma en el que se hizo el elemento, subtítulos incluidos. Los idiomas que conoces aparecen primero. Cuando un idioma elegido no está en el archivo, Jellyfin elige esa pista. Los ajustes de anime se aplican cuando los metadatos identifican el elemento como anime. Original requiere Jellyfin 12 o posterior; en 10.11 se usa la pista predeterminada de Jellyfin. Al emitir a un televisor, el receptor elige.
settings-track-language-server = Predeterminado de Jellyfin
settings-track-language-original = Original
settings-track-language-off = Desactivados
settings-movie-tracks = Pistas de películas
settings-movie-tracks-description = El audio y los subtítulos con los que empieza una película en este dispositivo. Ábrelo y usa el botón Audio o Subtítulos de un idioma.
settings-series-tracks = Pistas de series
settings-series-tracks-description = El audio y los subtítulos con los que empieza un episodio en este dispositivo. Ábrelo y usa el botón Audio o Subtítulos de un idioma.
settings-anime-tracks = Pistas de anime
settings-anime-tracks-description = El audio y los subtítulos con los que empieza un anime en este dispositivo cuando sus metadatos lo identifican. Ábrelo y usa el botón Audio o Subtítulos de un idioma.
settings-track-languages-picker-help = Usa el botón Audio o Subtítulos de cada idioma. Si vuelves a elegir el botón seleccionado, esa pista vuelve al valor predeterminado de Jellyfin.
settings-track-languages-search = Buscar idiomas
settings-track-languages-done = Listo
settings-track-languages-column-audio = Audio
settings-track-languages-column-subtitles = Subtítulos
settings-track-languages-use-audio = Usar audio en { $language }
settings-track-languages-use-subtitles = Usar subtítulos en { $language }
settings-track-languages-server-both = Servidor: audio en { $audio }, subtítulos en { $subtitles }
settings-track-languages-server-audio = Servidor: audio en { $audio }; los subtítulos se eligen para cada título
settings-track-languages-server-subtitles = Servidor: el audio se elige para cada título; subtítulos en { $subtitles }
settings-track-languages-server-none = El servidor elige para cada título
settings-track-languages-opener-value = Audio: { $audio }; subtítulos: { $subtitles }
settings-track-language-jellyfin-short = Jellyfin
settings-autoplay = Reproducir el siguiente episodio automáticamente
settings-autoplay-description = Cuando termina un episodio, así el reproductor sigue abierto. A partir del siguiente elemento.
settings-autoplay-unset = activado
settings-seek-step = Salto de avance y retroceso
settings-seek-step-description = Cuánto saltan las flechas, los botones de saltar, el doble toque y el avance rápido de un mando a distancia. Se aplica al momento.
settings-seek-step-unset = 10 s
settings-default-speed = Velocidad predeterminada
settings-default-speed-description = La velocidad con la que empieza la reproducción al abrir la aplicación. Una velocidad elegida en el reproductor pasa a los elementos siguientes.
settings-default-speed-unset = 1×
settings-skip-intro = Intros
settings-skip-intro-description = Preguntar muestra un botón para saltar, Saltar salta solo y permite deshacer, Desactivado no hace ninguna de las dos cosas. Nunca salta solo en un grupo de SyncPlay. A partir del siguiente elemento.
settings-skip-intro-unset = preguntar
settings-skip-recap = Resúmenes
settings-skip-recap-description = Preguntar muestra un botón para saltar, Saltar salta solo y permite deshacer, Desactivado no hace ninguna de las dos cosas. Nunca salta solo en un grupo de SyncPlay. A partir del siguiente elemento.
settings-skip-recap-unset = preguntar
settings-skip-preview = Avances
settings-skip-preview-description = Preguntar muestra un botón para saltar, Saltar salta solo y permite deshacer, Desactivado no hace ninguna de las dos cosas. Nunca salta solo en un grupo de SyncPlay. A partir del siguiente elemento.
settings-skip-preview-unset = preguntar
settings-skip-commercial = Anuncios
settings-skip-commercial-description = Preguntar muestra un botón para saltar, Saltar salta solo y permite deshacer, Desactivado no hace ninguna de las dos cosas. Nunca salta solo en un grupo de SyncPlay. A partir del siguiente elemento.
settings-skip-commercial-unset = preguntar
settings-skip-credits = Créditos
settings-skip-credits-description = Preguntar muestra un botón para saltar cuando no hay episodio siguiente que ofrecer. Saltar va al final de los créditos, lo que reproduce el episodio siguiente. Desactivado lo deja a la tarjeta del episodio siguiente. A partir del siguiente elemento.
settings-skip-credits-unset = desactivado
settings-skip-ask = Preguntar
settings-skip-skip = Saltar
settings-skip-off = Desactivado
settings-bitrate = Tasa de bits máxima de transmisión
settings-bitrate-description = El servidor transcodifica los vídeos que superan esta tasa de bits. Bájala para conexiones lentas. Automática mide la conexión antes de reproducir (como mucho cada 10 minutos) y usa el 80 % de ella, y guarda el límite para cuando se desactive. Se lee cuando empieza el siguiente elemento.
settings-bitrate-unset = sin límite
settings-bitrate-auto-measured = Automática (medida)
settings-bitrate-auto = Automática
settings-bitrate-unlimited = Sin límite
settings-cast-bitrate = Tasa de bits de Chromecast
settings-cast-bitrate-description = Lo máximo a lo que transmite un Chromecast o Google TV cuando envías contenido; el servidor transcodifica lo que lo supere. Automática lo deja en manos de la TV, que mide su conexión. Se envía con la siguiente orden a la TV, que lo mantiene hasta que se cambie.
settings-cast-bitrate-unset = automática
settings-player = Reproductor
settings-player-description = Media3 reproduce con los decodificadores del propio Android, mantiene el HDR y gasta menos batería. mpv reproduce más tipos de archivo y muestra los subtítulos con estilo (ASS) tal como se hicieron. Se lee cuando empieza el siguiente elemento.
settings-player-unset = Media3
settings-hevc = Pedir HEVC cuando el servidor transcodifica
settings-hevc-description = HEVC necesita la mitad de ancho de banda que H.264 para la misma imagen, pero al servidor le cuesta mucho más codificarlo. Solo se usa si el servidor lo permite (Panel › Reproducción › Transcodificación). Se lee cuando empieza el siguiente elemento.
settings-hevc-unset = desactivado
settings-audio-device = Dispositivo de salida
settings-audio-device-description = Dónde suena el sonido. Si el dispositivo elegido no está al empezar un vídeo, el sonido sale por el automático. Se lee cuando empieza el siguiente elemento.
settings-audio-device-unset = Automático
settings-audio-device-auto = Automático
settings-audio-device-missing = { $name } (no encontrado)
settings-audio-channels = Canales
settings-audio-channels-description = Cuántos canales van al dispositivo. Automático usa lo que el sistema dice que acepta el dispositivo (estéreo cuando no lo sabe). Elige 5.1 o 7.1 para un sistema envolvente que mpv toma por estéreo, o Estéreo para mezclarlo todo en dos canales. Se lee cuando empieza el siguiente elemento.
settings-audio-channels-unset = Automático
settings-audio-channels-auto = Automático
settings-audio-channels-stereo = Estéreo
settings-passthrough-ac3 = Pasar AC-3 sin decodificar
settings-passthrough-ac3-description = Envía el Dolby Digital al receptor tal cual, para que lo decodifique él, en lugar de decodificarlo aquí. Necesita un receptor por HDMI o S/PDIF que acepte el formato. Se lee cuando empieza el siguiente elemento.
settings-passthrough-eac3 = Pasar E-AC-3 sin decodificar
settings-passthrough-eac3-description = Envía el Dolby Digital Plus al receptor tal cual. Necesita un receptor que lo acepte por HDMI. Un vídeo transcodificado también conserva su E-AC-3. Se lee cuando empieza el siguiente elemento.
settings-passthrough-dts = Pasar DTS sin decodificar
settings-passthrough-dts-description = Envía el DTS (el núcleo, no el DTS-HD) al receptor tal cual. Necesita un receptor por HDMI o S/PDIF que lo acepte. Se lee cuando empieza el siguiente elemento.
settings-passthrough-dts-hd = Pasar DTS-HD sin decodificar
settings-passthrough-dts-hd-description = Envía el DTS-HD Master Audio al receptor tal cual. Necesita un receptor y una conexión HDMI que lo acepten. Se lee cuando empieza el siguiente elemento.
settings-passthrough-truehd = Pasar TrueHD sin decodificar
settings-passthrough-truehd-description = Envía el Dolby TrueHD al receptor tal cual. Necesita un receptor y una conexión HDMI que lo acepten. Se lee cuando empieza el siguiente elemento.
settings-passthrough-unset = desactivado
settings-audio-exclusive = Modo exclusivo
settings-audio-exclusive-description = Se queda con el dispositivo de audio solo para esta aplicación mientras reproduce, lo que el paso directo y la salida sin alterar suelen necesitar. Los demás programas se quedan sin sonido mientras tanto. Solo algunas salidas lo tienen (WASAPI en Windows, PipeWire y CoreAudio en el resto). Se lee cuando empieza el siguiente elemento.
settings-audio-exclusive-unset = desactivado
settings-subtitles-note = Cómo se ven los subtítulos de texto como SRT; los subtítulos con estilo (ASS) mantienen su aspecto y solo cambian de tamaño. El menú de ajustes del reproductor también cambia el tamaño mientras ves algo.
settings-subtitle-tracks-note = Configura los idiomas de los subtítulos de este dispositivo en Idiomas de reproducción.
settings-subtitle-color = Color
settings-subtitle-color-description = De los subtítulos de texto. Se lee cuando empieza el siguiente elemento.
settings-subtitle-color-unset = blanco
settings-color-white = Blanco
settings-color-yellow = Amarillo
settings-subtitle-style = Estilo
settings-subtitle-style-description = Un contorno, o una caja oscura translúcida, detrás de los subtítulos de texto. Se lee cuando empieza el siguiente elemento.
settings-subtitle-style-unset = contorno
settings-style-outline = Contorno
settings-style-box = Caja oscura
settings-subtitle-size = Tamaño
settings-subtitle-size-description = Compartido con el menú de ajustes del reproductor. Pasa al gestor de reproducción al momento, así que una sesión en curso cambia con él.
settings-subtitle-size-unset = 100 %
settings-subtitle-sync = Sincronización de subtítulos
settings-subtitle-sync-description = Tabbyfin admite LAPSE, un plugin opcional de Jellyfin que corrige el sincronismo de los subtítulos. Las sincronizaciones empiezan en el reproductor o en el menú de un elemento; los motores, la confianza y la sincronización en lote se quedan en el panel del plugin.
settings-subtitle-sync-checking = Comprobando…
settings-subtitle-sync-available = Disponible
settings-subtitle-sync-no-access = Sin acceso
settings-subtitle-sync-missing = Plugin no instalado
settings-subtitle-sync-failed = La comprobación falló
settings-subtitle-sync-check-again = Comprobar de nuevo
settings-subtitle-sync-guide = Guía de instalación de LAPSE
settings-subtitle-sync-guide-description = Cómo instalar el plugin y permitir la sincronización de subtítulos a tu cuenta.
settings-subtitle-sync-guide-open = Abrir la guía
settings-intro-skipper = Intro Skipper
settings-intro-skipper-description = Tabbyfin ya usa los segmentos multimedia de Intro Skipper para Saltar la intro y Saltar los créditos, así que aquí no hay nada que activar. Cuándo saltar se configura en Este dispositivo, en Reproducción.
settings-intro-skipper-checking = Comprobando…
settings-intro-skipper-available = Disponible
settings-intro-skipper-missing = Plugin no instalado
settings-intro-skipper-not-active = Inactivo
settings-intro-skipper-admin = Requiere administrador
settings-intro-skipper-failed = La comprobación falló
settings-intro-skipper-refresh = Actualizar el estado de Intro Skipper
settings-intro-skipper-open = Abrir Jellyfin
settings-intro-skipper-guide = Guía de instalación de Intro Skipper
settings-intro-skipper-guide-description = Cómo instalar el plugin. El Intro Skipper actual requiere Jellyfin 12.4 o posterior.
settings-intro-skipper-guide-open = Abrir la guía
settings-subtitle-sync-auto-select = Seleccionar automáticamente el subtítulo corregido
settings-subtitle-sync-auto-select-description = Cambia a la pista corregida tras una sincronización y la recuerda para la próxima reproducción. Desactivado, deja la pista actual como está; la lista actualizada muestra la nueva pista para elegirla.
settings-subtitle-sync-auto-select-unset = activado
settings-subtitle-sync-reset-delay = Restablecer el retardo manual de subtítulos tras sincronizar
settings-subtitle-sync-reset-delay-description = Un retardo manual compensaba el sincronismo del archivo antiguo, así que se borra al seleccionar la pista corregida. El retardo de audio siempre se mantiene.
settings-subtitle-sync-reset-delay-unset = activado
settings-wifi-only = Descargar solo con wifi
settings-wifi-only-description = Con datos móviles, las descargas esperan al wifi, y la que esté en curso se detiene y continúa donde estaba cuando vuelva el wifi. Se aplica al momento.
settings-wifi-only-unset = activado
settings-downloads-folder = Carpeta de descargas
settings-downloads-folder-description = La carpeta propia de la aplicación en el almacenamiento compartido del teléfono. Desinstalar la aplicación la elimina.
settings-image-cache = Caché de imágenes
settings-image-cache-description = Los pósteres y fondos se guardan aquí y se vuelven a cargar cuando las páginas los piden de nuevo.
settings-logs = Registros
settings-logs-description = Cada día se escribe un archivo de registro. Adjúntalo a los informes de errores.
settings-version = Versión
settings-check-for-updates = Avisarme cuando salga una versión nueva
settings-check-for-updates-description = Consulta las versiones de GitHub una vez al día, al iniciar la aplicación.
settings-check-for-updates-unset = activado
settings-user = Usuario
settings-server = Servidor
settings-address = Dirección
settings-server-version = Versión de Jellyfin
settings-languages-note = Jellyfin los usa cuando este dispositivo no tiene un valor propio en Idiomas de reproducción, y para las demás aplicaciones. Los menús del reproductor cambian las pistas mientras ves algo. A partir del siguiente elemento.
settings-audio-language = Idioma del audio
settings-audio-language-description = La pista de audio en este idioma, cuando el archivo la tiene.
settings-play-default-audio = Reproducir la pista de audio predeterminada
settings-play-default-audio-description = La pista que el archivo marca como predeterminada, sea cual sea su idioma.
settings-remember-audio = Recordar la pista de audio que elijo
settings-remember-audio-description = Una pista elegida a mano se vuelve a elegir en los siguientes episodios de la serie.
settings-subtitle-language = Idioma de los subtítulos
settings-subtitle-language-description = El idioma que busca el modo de subtítulos.
settings-subtitle-mode = Modo de subtítulos
settings-subtitle-mode-description = Qué subtítulos se activan solos. Predeterminado: los que el archivo marca como predeterminados o forzados. Inteligente: los del idioma de los subtítulos cuando el audio está en otro. Solo forzados: solo los forzados. Siempre: los del idioma de los subtítulos, sea cual sea el audio. Ninguno: ninguno hasta que se elija uno.
settings-mode-default = Predeterminado
settings-mode-smart = Inteligente
settings-mode-only-forced = Solo forzados
settings-mode-always = Siempre
settings-mode-none = Ninguno
settings-remember-subtitles = Recordar los subtítulos que elijo
settings-remember-subtitles-description = Los subtítulos elegidos a mano, o desactivados, se vuelven a elegir en los siguientes episodios de la serie.
settings-hide-played-in-latest = No mostrar lo ya visto en Novedades
settings-hide-played-in-latest-description = Las filas de Novedades de Inicio solo muestran lo que no has visto. Inicio se vuelve a cargar al guardarlo.
settings-home-sections-note = Qué secciones muestra Inicio, y las bibliotecas que contienen, siguen tu perfil de Jellyfin (Ajustes › Inicio en el cliente web).
settings-no-match = Ningún ajuste coincide con «{ $query }».
settings-kept-on-device = Se guarda en este ordenador, para todas las cuentas que inicien sesión aquí.
settings-kept-in-integrations = Plugins opcionales conectados a este servidor Jellyfin.
settings-kept-in-account = Se guarda en la cuenta de { $user } en el servidor, así el cliente web y las otras aplicaciones de Jellyfin lo comparten.
settings-kept-in-account-on = Se guarda en la cuenta de { $user } en { $server }, así el cliente web y las otras aplicaciones de Jellyfin lo comparten.
settings-saving = Guardando…
settings-saved-to-server = Guardado en el servidor
settings-signed-in-as = Sesión iniciada como { $user } en { $server }
settings-key-config = { $key } en el archivo de configuración
settings-key-config-unset = { $key } en el archivo de configuración · sin definir: { $unset }
settings-key-profile = { $key } en tu perfil de Jellyfin
settings-preview = Vista previa · { $name }
settings-preview-show = Serie de ejemplo
settings-preview-subtitle = Así se ven tus subtítulos.
settings-reset-default = Volver al valor predeterminado
settings-reset-default-tooltip = Volver al valor predeterminado: { $default }
settings-on = Activado
settings-off = Desactivado
settings-clear = Vaciar
settings-open-folder = Abrir carpeta
settings-image-cache-cleared = Se ha vaciado la caché de imágenes.
settings-image-cache-failed = No se ha podido vaciar la caché de imágenes. Cierra lo que esté usando su carpeta y vuelve a intentarlo.
settings-logs-folder-failed = No se ha podido abrir la carpeta de registros ({ $path }).
settings-save-failed = No se han podido guardar tus ajustes en el servidor. Han vuelto a como los tiene el servidor.
settings-config-save-failed = No se ha podido guardar este ajuste en este dispositivo. Comprueba que la carpeta de ajustes admita escritura y tenga espacio libre.
settings-load-failed = No se han podido cargar tus ajustes desde el servidor.
settings-loading = Cargando tus ajustes desde el servidor…
settings-retry = Reintentar
settings-any-language = Cualquier idioma

## shell

shell-home = Inicio
shell-libraries = Bibliotecas
shell-back = Atrás
shell-settings = Ajustes
shell-syncplay = Ver juntos (SyncPlay)
shell-search = Buscar
shell-search-page = Buscar en { $page }
shell-clear-search = Borrar búsqueda
menu-filter = Filtrar
menu-no-matches = Nada coincide con «{ $search }».
shell-account-on = { $name } en { $server }
shell-downloads = Descargas
shell-add-account = Añadir cuenta…
shell-switch-user = Cambiar de usuario
shell-more-tabs = Más
shell-authorise-device = Autorizar un dispositivo…
shell-sign-out = Cerrar sesión

shell-syncplay-title = Ver juntos
shell-syncplay-description = Reproduce en sincronía con otras personas de este servidor.
shell-syncplay-empty = Ahora mismo nadie está viendo nada en grupo.
shell-syncplay-join-section = Unirse a un grupo
shell-syncplay-new-group = Grupo nuevo
shell-syncplay-anything = Todo lo que reproduzcas ahora se reproduce para todos los de aquí.
shell-syncplay-leave = Salir del grupo
shell-syncplay-join-label = Unirse a { $group }, con { $people }
shell-syncplay-join = Unirse
shell-people-nobody = nadie todavía
shell-people-and = { $others } y { $last }
shell-group-status-playing = Reproduciendo
shell-group-status-waiting = Esperando a todos
shell-group-status-paused = En pausa
shell-group-status-idle = Nada en reproducción
shell-group-subtitle = { $people } · { $status }
shell-group-watching = Viendo · { $count }
shell-group-you = tú
shell-queue = Cola
shell-queue-repeat-off = Repetición desactivada
shell-queue-repeat-all = Repitiendo la cola
shell-queue-repeat-one = Repitiendo uno
shell-queue-shuffle-on = Mezclar activado
shell-queue-shuffle-off = Mezclar desactivado
shell-queue-playing = { $name }, en reproducción
shell-queue-remove = Quitar (Supr)
shell-new-group-name = Grupo de { $user }

shell-offline = Sin conexión
shell-offline-hint = No se puede contactar con el servidor. Tus descargas están aquí, y la aplicación sigue intentándolo.

shell-update-message = Ya está disponible la versión { $version } (esta es la { $current }).
shell-update-title = Actualización disponible
shell-update-download = Descargar
shell-back-online = Vuelves a tener conexión.

shell-toast-close = Cerrar
shell-toast-information = Información
shell-toast-success = Correcto
shell-toast-error = Error

shell-error-invalid-url = Eso no parece una dirección de servidor válida.
shell-error-timeout = El servidor ha tardado demasiado en responder.
shell-error-connect = No se ha podido contactar con el servidor. Comprueba la dirección y tu conexión.
shell-error-broken = Se ha cortado la conexión con el servidor. Puede que se esté reiniciando.
shell-error-starting = El servidor aún se está iniciando.
shell-error-expired = Tu sesión ha caducado. Vuelve a iniciar sesión.
shell-error-forbidden = Esta cuenta no tiene permiso para hacer eso.
shell-error-not-found = El servidor no ha encontrado lo que se ha pedido.
shell-error-decode = El servidor ha enviado una respuesta que esta aplicación no entiende.
shell-error-stalled = El servidor no ha enviado nada en 30 segundos.
shell-error-socket = Ha fallado la conexión en directo con el servidor.
shell-error-status = El servidor ha devuelto un error ({ $status }).

login-cancel = Cancelar
login-use-another-server = Usar otro servidor
login-min-version = Funciona con Jellyfin { $version } o posterior
login-back-to-account = Volver a tu cuenta
login-quick-connect-title = Aprueba este inicio de sesión
login-quick-connect-subtitle = Introduce este código en Conexión rápida, en una aplicación de Jellyfin en la que hayas iniciado sesión.
login-to-server = Iniciar sesión en { $server }
login-server-line = Jellyfin { $version } en { $host }
login-welcome-back = Hola de nuevo
login-welcome-back-subtitle = Elige una cuenta para seguir viendo.
login-welcome = Te damos la bienvenida a Tabbyfin
login-welcome-subtitle = Vamos a buscar tu servidor de Jellyfin.
login-address-required = Introduce la dirección de tu servidor.
login-username-required = Introduce tu nombre de usuario.
login-wrong-credentials = Nombre de usuario o contraseña incorrectos.
login-quick-connect-off = La Conexión rápida está desactivada en este servidor.
login-quick-connect-expired = El código de Conexión rápida ha caducado. Vuelve a intentarlo.
login-reconnect = Volverás a iniciar sesión automáticamente en cuanto el servidor responda.
login-remove-account = Quitar esta cuenta
login-server-address = Dirección del servidor
login-other-server = O conéctate a otro servidor
login-found-servers = Servidores encontrados en tu red
login-found-server = { $name } en { $address }
login-address-hint = jellyfin.example.com o 192.168.1.10:8096
login-connect = Conectar
login-username = Nombre de usuario
login-password = Contraseña
login-hide-password = Ocultar contraseña
login-show-password = Mostrar contraseña
login-sign-in = Iniciar sesión
login-quick-connect = Usar Conexión rápida
login-waiting-approval = Esperando la aprobación…
login-no-version = El servidor no ha indicado su versión.
login-version-too-old = Este servidor usa Jellyfin { $version }. Tabbyfin necesita la { $needed } o posterior.
login-server-starting = El servidor se está iniciando. Esperando…
login-not-jellyfin = Esa dirección no parece un servidor de Jellyfin.
login-error-certificate = El certificado del servidor no es de confianza. Comprueba la dirección o el certificado del servidor.
login-unencrypted-title = ¿Conectar sin cifrado?
login-unencrypted-notice = Este servidor no ha respondido por HTTPS, así que tu contraseña y lo que ves viajarían sin cifrar. Es habitual en un servidor de tu propia red y un riesgo en cualquier otro sitio.
login-connect-anyway = Conectar de todos modos
login-unreachable = No se ha podido contactar con el servidor.

dialog-sharing = Todos los de este servidor pueden verla
dialog-delete-note = La lista se elimina del servidor para todas las personas con las que se comparte. Lo que contiene se queda en tus bibliotecas.
dialog-added = Añadido a { $name }.
dialog-created = Se ha creado la lista { $name }.
dialog-save-queue = Guardar la cola como lista
dialog-save-queue-count = { $count ->
    [one] Una lista de { $count } elemento: lo que se reproduce y lo que está en la cola.
   *[other] Una lista de { $count } elementos: lo que se reproduce y lo que está en la cola.
    }
dialog-already-there = { $item } ya está en { $name }.
dialog-cant-change = No puedes cambiar { $name }; es de otra persona.
dialog-add-to-playlist = Añadir a una lista
dialog-add-subtitle = Elige una de tus listas, o escribe un nombre para crear una nueva.
dialog-loading-playlists = Cargando listas…
dialog-no-playlist-named = No hay ninguna lista con ese nombre.
dialog-no-playlists = Aún no hay listas. Escribe un nombre para crear una.
dialog-edit-playlist = Editar lista
dialog-name = Nombre
dialog-checking-sharing = Comprobando quién puede verla…
dialog-save = Guardar
dialog-deleted = Se ha eliminado { $name }.
dialog-delete-forbidden = { $name } es de otra persona; no se puede eliminar.
dialog-authorise-title = Autorizar un dispositivo
dialog-authorise-note = Introduce el código que muestra el otro dispositivo en Conexión rápida. Iniciará sesión como { $name }.
dialog-authorise-code = Código
dialog-authorise = Autorizar
dialog-authorise-done = El dispositivo ha iniciado sesión.
dialog-authorise-wrong = Ese código no es correcto o ha caducado. Revisa el otro dispositivo y vuelve a intentarlo.
dialog-authorise-off = La Conexión rápida está desactivada en este servidor.
dialog-authorise-failed = No se ha podido autorizar ese código. Puede que ya se haya usado.
dialog-delete-title = ¿Eliminar «{ $name }»?
dialog-delete = Eliminar
dialog-new-playlist = Lista nueva «{ $name }»
dialog-row-label = { $name }, { $detail }
dialog-item-count = { $count ->
    [one] { $digits } elemento
   *[other] { $digits } elementos
  }
dialog-playlist-forbidden = Esta lista es de otra persona; no se puede cambiar.

## downloads-and-casting

# Las descargas, y el aviso que la plataforma muestra de ellas (la notificación de Android).
downloads-title = Descargas
downloads-on-device = En este dispositivo
downloads-delete = Eliminar
downloads-pause = Pausar
downloads-resume = Reanudar
downloads-summary-space = { $count ->
    [one] { $count } elemento
   *[other] { $count } elementos
    } · { $size } en este dispositivo · { $free } libres
downloads-summary-size = { $count ->
    [one] { $count } elemento
   *[other] { $count } elementos
    } · { $size } en este dispositivo
downloads-percent = { $percent }%
downloads-percent-left = { $percent }% · { $time }
downloads-time-minutes = { $count } min
downloads-time-seconds = { $count } s
downloads-empty = Aún no hay nada descargado. Descarga una película o un episodio desde su página o su menú.
downloads-summary-done = { $count ->
    [one] { $count } descargado, { $size }
   *[other] { $count } descargados, { $size }
  }
downloads-summary-coming = { $count } por descargar
downloads-summary-failed = { $count ->
    [one] { $count } con error
   *[other] { $count } con error
  }
downloads-status-waiting-wifi = Esperando al wifi
downloads-status-waiting = Esperando para descargar
downloads-status-paused = En pausa
downloads-status-progress = { $done } de { $total } · { $percent } %
downloads-status-so-far = { $done } hasta ahora
downloads-status-failed = Error: { $message }
downloads-action-play = Reproducir
downloads-action-remove = Quitar descarga
downloads-action-retry = Reintentar descarga
downloads-action-remove-queued = Quitar de las descargas
downloads-action-cancel = Cancelar descarga
downloads-activity-waiting-wifi = Esperando al wifi
downloads-activity-downloading = Descargando
downloads-activity-to-come = { $count ->
    [one] { $count } descarga pendiente
   *[other] { $count } descargas pendientes
  }
downloads-activity-progress = { $done } de { $total }
downloads-activity-so-far = { $done } hasta ahora
downloads-activity-more = { $count } más por descargar
downloads-toast-downloaded = Se ha descargado { $title }
downloads-toast-failed = No se ha podido descargar { $title }: { $message }
downloads-error-not-downloadable = Este elemento no se puede descargar de este servidor.
downloads-error-not-media = Solo se pueden descargar vídeos, y las series y temporadas que los contienen.
downloads-error-stopped = la descarga se ha detenido inesperadamente
downloads-error-folder = no se ha podido crear su carpeta: { $error }
downloads-error-no-media = el servidor no ha devuelto ningún medio reproducible
downloads-error-write-item = no se ha podido escribir { $file }: { $error }
downloads-error-open = no se ha podido abrir el archivo: { $error }
downloads-error-restart = no se ha podido reiniciar el archivo: { $error }
downloads-error-continue = no se ha podido continuar el archivo: { $error }
downloads-error-write = no se ha podido escribir el archivo: { $error }
downloads-error-partial = recibidos { $done } de { $total } bytes
downloads-error-finish = no se ha podido terminar el archivo: { $error }
downloads-error-no-space = no hay suficiente espacio libre: hacen falta { $needed } y hay { $free } libres

# El envío a una TV: el panel, la barra y los avisos.
cast-title = Enviando
cast-status-casting = Enviando
cast-status-reconnecting = Reconectando
cast-panel-title = Enviar a una TV
cast-panel-note = Reproduce en un Chromecast o Google TV de esta red. Tu TV lo reproduce; esta aplicación es el mando.
cast-looking = Buscando TV en esta red…
cast-section-network = En esta red
cast-device-casting = { $device }, enviando
cast-device-reconnect = Reconectar con { $device }
cast-device-cast = Enviar a { $device }
cast-device-running = Jellyfin está abierto
cast-device-group = Grupo
cast-stop = Dejar de enviar
cast-disconnect-leave = Desconectar y dejar que siga reproduciendo
cast-back-10s = Retroceder 10 s
cast-forward-10s = Avanzar 10 s
cast-volume = Volumen de la TV
cast-stop-join-title = ¿Dejar de enviar para unirte?
cast-stop-create-title = ¿Dejar de enviar para crear un grupo?
cast-stop-note = Un grupo de SyncPlay se reproduce aquí, sincronizado con los demás, así que se deja de enviar a { $device }. Lo que reproduce también se detiene.
cast-bar-label-on = { $name }, en { $device }
cast-bar-label-reconnecting = { $name }, reconectando con { $device }
cast-bar-play = Reproducir
cast-bar-pause = Pausa
cast-bar-reconnecting = Reconectando con { $device }…
cast-bar-series = { $series } · en { $device }
cast-bar-on = en { $device }
cast-button = Enviar a una TV
cast-button-casting = Enviando (enviar a una TV)
cast-button-off-in-group = Enviar a una TV (desactivado en un grupo de SyncPlay)
cast-toast-casting = Enviando a { $device }
cast-toast-play-failed = La TV no ha podido reproducir esto ({ $code }).
cast-toast-unreachable = La TV no ha podido contactar con el servidor en { $address }. Necesita una dirección a la que la TV pueda llegar en esta red.
cast-toast-lost = Se ha perdido la conexión con { $device }.
cast-toast-stopped = { $device } ha dejado de reproducir.
cast-toast-leave-group = Sal del grupo de SyncPlay para enviar a una TV.
cast-error-connect = No se ha podido conectar con { $device }.
cast-error-launch = { $device } no ha podido iniciar Jellyfin.
cast-error-wrong-app = { $device } ha iniciado una aplicación que no es el receptor de Jellyfin.
cast-unknown-error = error desconocido

# SyncPlay: las novedades del grupo, como avisos.
syncplay-joined = Te has unido al grupo de SyncPlay { $group }
syncplay-left = Has salido de { $group }
syncplay-gone = Ese grupo de SyncPlay ya no existe.
syncplay-no-access = Alguien del grupo no tiene acceso a este elemento.
syncplay-user-joined = { $user } se ha unido
syncplay-user-left = { $user } ha salido
syncplay-error = SyncPlay: { $message }
syncplay-load-failed = No se ha podido cargar el elemento del grupo: { $message }

item-search-subtitles = Buscar subtítulos…
player-search-subtitles = Buscar subtítulos…
subtitle-search-title = Buscar subtítulos
subtitle-search-language = Idioma
subtitle-search-searching = Buscando…
subtitle-search-none = No se han encontrado subtítulos en { $language }. Si una búsqueda nunca encuentra ninguno, puede que el servidor no tenga configurado un proveedor de subtítulos; un administrador puede añadir uno, como Open Subtitles, en los complementos del panel de control.
subtitle-search-forbidden = Tu cuenta no tiene permiso para buscar subtítulos.
subtitle-search-downloading = Descargando…
subtitle-search-added = Subtítulo añadido
subtitle-search-not-downloaded = El servidor no ha podido descargar ese subtítulo. Prueba con otro.
subtitle-search-exact = Coincidencia exacta
subtitle-search-downloads = { $count ->
    [one] { $digits } descarga
   *[other] { $digits } descargas
  }
subtitle-search-rating = Valoración { $rating }
subtitle-search-row-label = { $name }, { $detail }

subtitle-sync-entry = Sincronizar subtítulo…
subtitle-sync-title = Sincronizar subtítulo
subtitle-sync-loading = Cargando subtítulos…
subtitle-sync-none = Este elemento no tiene subtítulos en el servidor.
subtitle-sync-unavailable = Tabbyfin admite la sincronización de subtítulos mediante el complemento LAPSE para Jellyfin, pero no está instalado en este servidor. Pide a un administrador que lo instale.
subtitle-sync-setup-guide = Guía de instalación de LAPSE
subtitle-sync-forbidden = Tu cuenta no tiene permiso para sincronizar subtítulos.
subtitle-sync-track = Subtítulo { $number }
subtitle-sync-unsupported = Incompatible
subtitle-sync-submit = Sincronizar
subtitle-sync-working = Sincronizando el subtítulo…
subtitle-sync-review = LAPSE creó un archivo candidato pero no ha podido confirmar su sincronización. Revísalo en el panel de LAPSE antes de usarlo.
subtitle-sync-failed = LAPSE no ha podido sincronizar este subtítulo.
subtitle-sync-not-changed = LAPSE ha dejado este subtítulo sin cambios y no hay ningún archivo corregido que usar.
subtitle-sync-no-verdict = LAPSE no ha indicado su nivel de confianza, así que Tabbyfin no aplicará el resultado. Actualiza el complemento LAPSE o revisa la sincronización en su panel.
subtitle-sync-engine-missing = El motor de LAPSE no está instalado. Pide al administrador del servidor que lo instale desde el panel de LAPSE.
subtitle-sync-missing-track = LAPSE ha sincronizado el subtítulo, pero Jellyfin aún no muestra la pista corregida.
subtitle-sync-unchanged = El subtítulo ya está sincronizado
subtitle-sync-added = Subtítulo sincronizado añadido
subtitle-sync-other-version = Subtítulo sincronizado añadido a otra versión
player-position = Posición
settings-subtitle-position = Posición
settings-subtitle-position-description = A qué altura de la imagen se colocan los subtítulos. Compartida con el menú de ajustes del reproductor. Pasa al gestor de reproducción al momento, así que una sesión en curso cambia con ella.
settings-subtitle-position-unset = Abajo
settings-subtitle-position-bottom = Abajo
settings-subtitle-position-raised = { $percent } % más arriba
