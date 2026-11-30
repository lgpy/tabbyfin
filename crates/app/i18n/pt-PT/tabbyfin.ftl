# A interface em português europeu: uma tradução de cada mensagem de `en/tabbyfin.ftl`, com
# as mesmas secções e argumentos.


## browse
home-title = Início
home-continue-watching = Continuar a ver
home-next-up = A seguir
home-favorites = Favoritos
home-latest = Mais recentes em { $library }
home-details = Detalhes
library-empty = O servidor ainda não tem bibliotecas.
library-title = Bibliotecas
library-count-movies = { $count ->
    [one] { $shown } filme
   *[other] { $shown } filmes
    }
library-count-shows = { $count ->
    [one] { $shown } série
   *[other] { $shown } séries
    }
library-count-collections = { $count ->
    [one] { $shown } coleção
   *[other] { $shown } coleções
    }
library-count-playlists = { $count ->
    [one] { $shown } lista de reprodução
   *[other] { $shown } listas de reprodução
    }
library-count-items = { $count ->
    [one] { $shown } item
   *[other] { $shown } itens
    }
library-sort-name = Nome
library-sort-added = Data de adição
library-sort-released = Data de lançamento
library-sort-rating = Classificação
library-sort-runtime = Duração
library-sort-random = Aleatório
library-progress-any = Qualquer estado
library-progress-unwatched = Por ver
library-progress-watched = Visto
library-progress-in-progress = A ver
library-resolution-any = Qualquer resolução
library-filter-sort = Ordenar por
library-filter-progress = Estado
library-filter-rating = Classificação
library-filter-year = Ano
library-filter-resolution = Resolução
library-filter-filters = Filtros
library-filter-clear = Limpar filtros
library-filter-values = Géneros e etiquetas
library-filter-order = Ordem
library-any-rating = Qualquer classificação
library-any-year = Qualquer ano
library-shuffle-again = Baralhar novamente
library-sort-ascending = Ordem ascendente
library-sort-descending = Ordem descendente
library-jump-to = Ir para { $letter }
library-nothing-matches = Nada corresponde a estes filtros.
library-nothing-yet = Ainda não há nada aqui.
library-item-count = { $count ->
    [one] { $count } item
   *[other] { $count } itens
    }
library-values-chosen-items = Escolhidos: { $chosen } · { $items }
library-values-chosen = Escolhidos: { $chosen }
library-values-none-match = Nenhum género ou etiqueta corresponde a “{ $search }”.
library-values-genres = Géneros
library-values-tags = Etiquetas
library-values-hint-touch = Toque uma vez para incluir, duas para excluir. Mantenha premido para limpar.
library-values-hint-mouse = Clique uma vez para incluir, duas para excluir. Clique com o botão direito para limpar.
library-values-find = Encontrar um género ou uma etiqueta
library-values-not = Exceto { $value }
library-values-count = { $count ->
    [one] { $count } filtro
   *[other] { $count } filtros
    }
library-values-two = { $first }, { $second }
library-done = Concluído
library-clear = Limpar
search-title = Pesquisar
search-type-to-search = Escreva na caixa de pesquisa para pesquisar.
search-no-results = Sem resultados.
search-movies = Filmes
search-shows = Séries
search-field-hint = Filmes, séries, episódios, pessoas
search-recent = Pesquisas recentes
search-recently-added = Adicionados recentemente
search-kind-all = Tudo
search-kind-titles = Filmes e séries
search-kind-episodes = Episódios
search-kind-people = Pessoas
search-clear-recent = Limpar as pesquisas recentes
favorites-films = Filmes
favorites-shows = Séries
favorites-episodes = Episódios
favorites-see-all = Ver tudo
favorites-see-all-films = Ver todos os filmes favoritos
favorites-see-all-shows = Ver todas as séries favoritas
favorites-see-all-episodes = Ver todos os episódios favoritos
favorites-count-shows = { $count ->
    [one] { $count } série
   *[other] { $count } séries
    }
favorites-empty = Ainda não há nada aqui. Marque um filme, uma série ou um episódio como favorito e ficará aqui.
item-seasons = Temporadas
item-in-this-collection = Nesta coleção
item-playlist = Lista de reprodução
item-episodes = Episódios
item-episode-count = { $count ->
    [one] { $count } episódio
   *[other] { $count } episódios
    }
item-season-count = { $count ->
    [one] { $count } temporada
   *[other] { $count } temporadas
    }
item-under-way = { $count } em curso
item-mark-watched = Marcar como visto
item-to-watch = { $count } por ver
item-watched = Visto
item-no-episodes = Não há episódios nesta temporada.
item-chapters = Capítulos
item-cast-and-crew = Elenco e equipa
item-extras = Extras
item-more-like-this = Semelhantes
item-play = Reproduzir
item-play-episode = Reproduzir { $episode }
item-play-all = Reproduzir tudo
item-play-from-beginning = Reproduzir desde o início
item-resume = Retomar
item-resume-episode = Retomar { $episode }
item-remove-from-continue = Remover de Continuar a ver
item-removed-from-continue = «{ $name }» removido de Continuar a ver
toast-undo = Anular
item-resume-from = Retomar a partir de { $time }
item-shuffle = Baralhar
item-trailer = Trailer
item-more = Mais
item-favorite = Favorito
item-from-start = Desde o início
item-add-to-playlist = Adicionar à lista de reprodução…
item-edit = Editar…
item-delete-playlist = Eliminar lista de reprodução…
item-version = Versão
item-version-number = Versão { $number }
item-nothing-to-play = Não há nada para reproduzir.
item-play-next = Reproduzir a seguir
item-play-from-here = Reproduzir a partir daqui
item-add-to-queue = Adicionar à fila
item-nothing-to-queue = Não há nada para adicionar à fila.
queue-played-next = { $name } será reproduzido a seguir.
queue-added = { $name } adicionado à fila.
queue-played-next-count = { $count ->
    [one] { $count } item de { $name } será reproduzido a seguir.
   *[other] { $count } itens de { $name } serão reproduzidos a seguir.
    }
queue-added-count = { $count ->
    [one] { $count } item de { $name } adicionado à fila.
   *[other] { $count } itens de { $name } adicionados à fila.
    }
item-download = Transferir
item-downloading = A transferir
item-downloaded = Transferido
item-download-all-episodes = Transferir todos os episódios
item-downloading-episodes = { $count ->
    [one] A transferir { $count } episódio
   *[other] A transferir { $count } episódios
    }
item-downloaded-rest = { $count ->
    [one] { $count } episódio transferido. Transferir os restantes
   *[other] { $count } episódios transferidos. Transferir os restantes
    }
item-waiting-to-download = A aguardar transferência. Cancelar transferência
item-waiting = A aguardar
item-downloading-progress = A transferir, { $progress }. Cancelar transferência
item-downloaded-size = Transferido, { $size }. Remover transferência
item-download-failed = A transferência falhou: { $message } Tentar transferir novamente
item-retry = Tentar novamente
item-cancel-download = Cancelar transferência
item-remove-download = Remover transferência
item-retry-download = Tentar transferir novamente
item-left = Faltam { $time }
item-runtime-hours-minutes = { $hours } h { $minutes } min
item-runtime-hours = { $hours } h
item-runtime-minutes = { $minutes } min
item-episode-label = T{ $season }:E{ $episode }
item-episode-label-short = E{ $episode }
person-director = Realizador
person-writer = Argumentista
person-producer = Produtor
person-guest-star = Convidado especial
person-composer = Compositor
person-conductor = Maestro
person-lyricist = Letrista
person-arranger = Arranjador
person-engineer = Engenheiro
person-mixer = Misturador
person-remixer = Remisturador
person-creator = Criador
person-artist = Artista
person-album-artist = Artista do álbum
person-author = Autor
person-illustrator = Ilustrador
person-penciller = Desenhador
person-inker = Arte-finalista
person-colorist = Colorista
person-letterer = Letrista de banda desenhada
person-cover-artist = Artista da capa
person-editor = Montador
person-translator = Tradutor
item-less = Menos
item-show-less = Mostrar menos
item-show-more = Mostrar mais
item-director = Realização
item-writers = Argumento
item-studio = Estúdio
item-playlist-not-yours = Esta lista de reprodução pertence a outra pessoa e não pode ser alterada.
item-ends-at = Termina às { $time }
item-film-count = { $count ->
    [one] { $count } filme
   *[other] { $count } filmes
    }
item-facts-genres = Géneros
item-facts-studio = Estúdio
item-facts-audio = Áudio
item-facts-subtitles = Legendas
item-collection = Coleção
item-playlist-overline = Lista
person-actor = Ator
person-born = Nascido a { $date }
person-born-in = Nascido a { $date } em { $place }
person-in-library = Na sua biblioteca · { $count }
date-format = { $day } de { $month } de { $year }
date-january = janeiro
date-february = fevereiro
date-march = março
date-april = abril
date-may = maio
date-june = junho
date-july = julho
date-august = agosto
date-september = setembro
date-october = outubro
date-november = novembro
date-december = dezembro
widget-back = Voltar
widget-cancel = Cancelar
widget-retry = Tentar novamente
widget-scroll-left = Deslocar para a esquerda
widget-scroll-right = Deslocar para a direita
widget-move-up = Mover para cima (Alt+Cima)
widget-move-down = Mover para baixo (Alt+Baixo)
widget-remove-from-playlist = Remover da lista de reprodução (Delete)
widget-watched-key = Visto (W)
widget-copy-code = Copiar código
widget-copied = Copiado
widget-error = Erro
widget-information = Informação
widget-warning = Aviso
widget-success = Sucesso
widget-decrease = Diminuir { $label }
widget-increase = Aumentar { $label }
widget-reset = Repor { $label }
widget-chapter-number = Capítulo { $number }
widget-unwatched = { $count } por ver
widget-included = { $label }, incluído
widget-excluded = { $label }, excluído

## player
player-back = Voltar (Esc)
player-starting = A iniciar a reprodução…
player-play = Reproduzir (Espaço)
player-pause = Pausar (Espaço)
player-back-seconds = Recuar { $seconds } s (Esquerda)
player-forward-seconds = Avançar { $seconds } s (Direita)
player-mute = Desativar o som (M)
player-unmute = Ativar o som (M)
player-fullscreen = Ecrã inteiro (F)
player-exit-fullscreen = Sair do ecrã inteiro (F)
player-settings = Definições de reprodução
player-subtitles = Legendas
player-audio = Áudio
player-chapters = Capítulos
player-queue = Fila (Q)
player-queue-empty = Não há nada na fila a seguir a este.
player-queue-save = Guardar como lista de reprodução…
player-seek = Posição
player-volume = Volume
player-cast = Transmitir para uma TV
player-cast-to-device = A transmitir para { $device }
player-resumed-from = Retomado a partir de { $time }
player-start-over = Começar de novo
player-up-next = A seguir
player-play-now = Reproduzir agora
player-cancel = Cancelar
player-chapter-number = Capítulo { $number }
player-previous = Anterior (Shift+P)
player-previous-episode = Episódio anterior (Shift+P)
player-previous-movie = Filme anterior (Shift+P)
player-next = Seguinte (Shift+N)
player-next-episode = Episódio seguinte (Shift+N)
player-next-movie = Filme seguinte (Shift+N)
player-version = Versão
player-version-number = Versão { $number }
player-tab-general = Geral
player-no-audio-tracks = Sem faixas de áudio
player-no-subtitles = Sem legendas
player-speed = Velocidade
player-size = Tamanho
player-delay = Atraso
player-aspect = Formato da imagem
player-aspect-fit = Ajustar
player-aspect-fill = Preencher
player-aspect-stretch = Esticar
player-deinterlace = Desentrelaçar
player-normal-in-syncplay = Normal em SyncPlay
player-badge-syncplay = SyncPlay
player-badge-transcoding = Transcodificação
player-sheet-settings = Definições
player-close = Fechar
player-second-subtitle = Segunda legenda
player-subtitles-off = Desligadas
player-track-number = Faixa { $index }
player-skip-intro = Saltar genérico
player-skip-recap = Saltar resumo
player-skip-preview = Saltar antevisão
player-skip-ad = Saltar anúncio
player-skip-credits = Saltar créditos
player-skipped-intro = Genérico saltado
player-skipped-recap = Resumo saltado
player-skipped-preview = Antevisão saltada
player-skipped-ad = Anúncio saltado
player-skipped-credits = Créditos saltados
player-undo = Anular
player-sleep = Temporizador de sono
player-sleep-off = Desativado
player-sleep-left = { $minutes } min
player-sleep-end = No fim
player-sleep-paused = Temporizador de sono: reprodução em pausa
player-info-title = Informação de reprodução
player-info-playing = A reproduzir
player-info-direct-play = Reprodução direta
player-info-direct-stream = Transmissão direta
player-info-transcoding = Transcodificação
player-info-because = Porque
player-info-container = Contentor
player-info-video = Vídeo
player-info-resolution = Resolução
player-info-frame-rate = Taxa de fotogramas
player-info-video-bitrate = Taxa de bits do vídeo
player-info-range = Gama
player-info-audio = Áudio
player-info-channels = Canais
player-info-audio-bitrate = Taxa de bits do áudio
player-info-decoder = Descodificador
player-info-decoder-software = Software
player-info-dropped = Fotogramas perdidos
player-info-buffered = Em memória intermédia
player-info-output = Saída
player-info-output-zero-copy = GPU, sem cópia
player-info-output-gpu = GPU
player-info-output-software = Software
player-info-output-surface = Superfície própria do leitor
player-info-fps = { $fps } fps
player-info-seconds = { $seconds } s
player-info-channel-count = { $count ->
    [one] { $count } canal
   *[other] { $count } canais
    }
player-info-reason =
    { $reason ->
        [ContainerNotSupported] O contentor não é suportado por este leitor
        [VideoCodecNotSupported] O codec de vídeo não é suportado por este leitor
        [AudioCodecNotSupported] O codec de áudio não é suportado por este leitor
        [SubtitleCodecNotSupported] O formato das legendas não é suportado por este leitor
        [AudioIsExternal] O áudio está num ficheiro à parte
        [SecondaryAudioNotSupported] Uma segunda faixa de áudio não é suportada
        [VideoProfileNotSupported] O perfil do vídeo não é suportado
        [VideoLevelNotSupported] O nível do vídeo não é suportado
        [VideoResolutionNotSupported] A resolução do vídeo é demasiado alta para este leitor
        [VideoBitDepthNotSupported] A profundidade de cor do vídeo não é suportada
        [VideoFramerateNotSupported] A taxa de fotogramas do vídeo não é suportada
        [VideoRangeTypeNotSupported] O formato HDR do vídeo não é suportado
        [VideoCodecTagNotSupported] A etiqueta do codec do vídeo não é suportada
        [RefFramesNotSupported] O vídeo usa demasiados fotogramas de referência
        [AnamorphicVideoNotSupported] Vídeo anamórfico não é suportado
        [InterlacedVideoNotSupported] Vídeo entrelaçado não é suportado
        [AudioChannelsNotSupported] O áudio tem mais canais do que este leitor aceita
        [AudioProfileNotSupported] O perfil do áudio não é suportado
        [AudioSampleRateNotSupported] A taxa de amostragem do áudio não é suportada
        [AudioBitDepthNotSupported] A profundidade de bits do áudio não é suportada
        [ContainerBitrateExceedsLimit] A taxa de bits excede o limite de transmissão
        [VideoBitrateNotSupported] A taxa de bits do vídeo é demasiado alta
        [AudioBitrateNotSupported] A taxa de bits do áudio é demasiado alta
        [UnknownVideoStreamInfo] O servidor não conseguiu ler os detalhes do vídeo
        [UnknownAudioStreamInfo] O servidor não conseguiu ler os detalhes do áudio
        [DirectPlayError] A reprodução direta falhou
        [StreamCountExceedsLimit] O ficheiro tem mais fluxos do que este leitor aceita
       *[other] { $reason }
    }
player-restarting = O leitor parou inesperadamente. A reiniciá-lo…
player-reconnecting = Perdeu-se a ligação ao servidor. A restabelecer a ligação…
player-crashing = O leitor está sempre a falhar neste item. O registo pode explicar porquê.
player-connection-lost = Perdeu-se a ligação ao servidor. Tente novamente quando o servidor voltar.
player-not-streamable = O servidor não consegue transmitir este item para esta aplicação.
player-server-refused = O servidor não vai reproduzir este item ({ $code }).
player-no-media = O servidor não devolveu nada que se possa reproduzir.
player-start-failed = Não foi possível iniciar o leitor: { $error }
player-mpv-android = O mpv não conseguiu arrancar. Escolha o Media3 como leitor em Definições › Reprodução.
player-mpv-missing-macos = A reprodução de vídeo precisa do libmpv, que não foi encontrado. Instale o mpv com o Homebrew (brew install mpv).
player-mpv-missing-windows = A reprodução de vídeo precisa do libmpv, que não foi encontrado. Falta o libmpv-2.dll junto do tabbyfin.exe; reinstale a aplicação.
player-mpv-missing-windows-dev = A reprodução de vídeo precisa do libmpv, que não foi encontrado. Falta o libmpv-2.dll junto do tabbyfin.exe; execute mise run dev:assets.
player-mpv-missing-linux = A reprodução de vídeo precisa do libmpv, que não foi encontrado. Instale o libmpv (o pacote libmpv2 no Debian e no Ubuntu).
player-download-path = O caminho do ficheiro transferido não é válido: { $path }
player-stream-open-failed = O leitor não conseguiu abrir o fluxo: { $error }
player-play-failed = O leitor não conseguiu reproduzir este ficheiro: { $error }

## settings
settings-title = Definições
settings-store-device = Este dispositivo
settings-store-integrations = Integrações
settings-store-server = Servidor Jellyfin
settings-section-appearance = Aspeto
settings-section-appearance-summary = Tema, tamanho do texto, animações e idioma
settings-section-playback = Reprodução
settings-section-playback-summary = Episódio seguinte, genéricos, qualidade e o leitor
settings-section-track-languages = Idiomas de reprodução
settings-section-track-languages-summary = Idiomas que conhece e faixas predefinidas para filmes, séries e anime
settings-section-audio = Áudio
settings-section-audio-summary = Dispositivo de saída, canais, passagem direta
settings-section-subtitles = Legendas
settings-section-subtitles-summary = Cor, estilo e tamanho
settings-section-downloads = Transferências
settings-section-downloads-summary = Apenas por Wi-Fi, e onde ficam guardadas
settings-section-storage = Armazenamento
settings-section-storage-summary = Cache de imagens e registos
settings-section-about = Acerca de
settings-section-about-summary = Versão e atualizações
settings-section-subtitle-sync = Sincronização de legendas
settings-section-subtitle-sync-summary = Estado do plugin e opções de sincronização
settings-section-intro-skipper = Intro Skipper
settings-section-intro-skipper-summary = Estado do plugin e opções de salto
settings-section-account = Conta
settings-section-account-summary = Quem tem sessão iniciada e o servidor
settings-section-languages = Idiomas
settings-section-languages-summary = Faixas de áudio e de legendas
settings-section-home = Início
settings-section-home-summary = O que as linhas de Início mostram
settings-language = Idioma
settings-language-description = O idioma da aplicação. Aplica-se de imediato.
settings-language-unset = o idioma do sistema
settings-language-system = Seguir o sistema ({ $language })
settings-theme = Tema
settings-theme-description = Escuro, claro ou o esquema de cores do ambiente de trabalho. Aplica-se de imediato.
settings-theme-unset = escuro
settings-theme-system = Seguir o sistema
settings-theme-light = Claro
settings-theme-dark = Escuro
settings-text-size = Tamanho do texto
settings-text-size-description = Aumenta ou reduz o texto e os controlos da aplicação, não a disposição. Aplica-se de imediato.
settings-text-size-unset = o tamanho de texto do sistema
settings-text-size-system = Seguir o sistema ({ $scale }%)
settings-animations = Animações
settings-animations-description = Animações e deslocamento suave. Aplica-se de imediato.
settings-animations-unset = ativadas
settings-spoilers = Proteção contra spoilers
settings-spoilers-description = Oculta as imagens e as sinopses dos episódios que ainda não viu. Aplica-se de imediato.
settings-spoilers-unset = desativada
settings-tracks-note = Defina os idiomas de áudio e de legendas para este dispositivo em Idiomas de reprodução.
settings-known-languages = Idiomas que conhece
settings-known-languages-description = Escolha os idiomas que conhece. Os idiomas assinalados aparecem primeiro nos seletores de idioma das faixas.
settings-known-languages-choose = Escolher idiomas
settings-track-languages-note = Estas opções aplicam-se ao iniciar a reprodução neste dispositivo e prevalecem sobre as faixas memorizadas ou predefinidas do Jellyfin. Cada linha combina os valores de áudio e de legendas de um tipo de título: abra-a e use o botão Áudio ou Legendas de um idioma. Original é o idioma em que o item foi feito, legendas incluídas, e requer o Jellyfin 12 ou posterior; na 10.11 é usada a faixa predefinida do Jellyfin. Os idiomas que conhece aparecem primeiro. Quando um idioma escolhido não está no ficheiro, é o Jellyfin que escolhe essa faixa. As predefinições de anime aplicam-se quando os metadados identificam o item como anime. Ao transmitir para uma televisão, o recetor escolhe.
settings-track-language-server = Predefinição do Jellyfin
settings-track-language-original = Original
settings-track-language-off = Desativadas
settings-movie-tracks = Faixas de filmes
settings-movie-tracks-description = O áudio e as legendas com que um filme começa neste dispositivo. Abra-a e use o botão Áudio ou Legendas de um idioma.
settings-series-tracks = Faixas de séries
settings-series-tracks-description = O áudio e as legendas com que um episódio começa neste dispositivo. Abra-a e use o botão Áudio ou Legendas de um idioma.
settings-anime-tracks = Faixas de anime
settings-anime-tracks-description = O áudio e as legendas com que um anime começa neste dispositivo quando os metadados o identificam. Abra-a e use o botão Áudio ou Legendas de um idioma.
settings-track-languages-picker-help = Use o botão Áudio ou Legendas de cada idioma. Escolher outra vez o botão selecionado devolve essa faixa à predefinição do Jellyfin.
settings-track-languages-search = Procurar idiomas
settings-track-languages-done = Concluir
settings-track-languages-column-audio = Áudio
settings-track-languages-column-subtitles = Legendas
settings-track-languages-use-audio = Usar áudio em { $language }
settings-track-languages-use-subtitles = Usar legendas em { $language }
settings-track-languages-server-both = Servidor: áudio em { $audio }, legendas em { $subtitles }
settings-track-languages-server-audio = Servidor: áudio em { $audio }; as legendas escolhem-se para cada título
settings-track-languages-server-subtitles = Servidor: o áudio escolhe-se para cada título; legendas em { $subtitles }
settings-track-languages-server-none = O servidor escolhe para cada título
settings-track-languages-opener-value = Áudio: { $audio }; legendas: { $subtitles }
settings-track-language-jellyfin-short = Jellyfin
settings-autoplay = Reproduzir o episódio seguinte automaticamente
settings-autoplay-description = Quando um episódio termina, para o leitor ficar aberto. A partir do item seguinte.
settings-autoplay-unset = ativado
settings-seek-step = Intervalo de salto
settings-seek-step-description = Quanto saltam as setas, os botões de saltar, o toque duplo e o avanço rápido de um comando remoto. Aplica-se logo.
settings-seek-step-unset = 10 s
settings-default-speed = Velocidade predefinida
settings-default-speed-description = A velocidade com que a reprodução começa ao abrir a aplicação. Uma velocidade escolhida no leitor passa para os itens seguintes.
settings-default-speed-unset = 1×
settings-skip-intro = Genéricos
settings-skip-intro-description = Perguntar mostra um botão para saltar, Saltar salta sozinho e permite anular, Desativado não faz nenhuma das duas. Nunca salta sozinho num grupo SyncPlay. A partir do item seguinte.
settings-skip-intro-unset = perguntar
settings-skip-recap = Resumos
settings-skip-recap-description = Perguntar mostra um botão para saltar, Saltar salta sozinho e permite anular, Desativado não faz nenhuma das duas. Nunca salta sozinho num grupo SyncPlay. A partir do item seguinte.
settings-skip-recap-unset = perguntar
settings-skip-preview = Antevisões
settings-skip-preview-description = Perguntar mostra um botão para saltar, Saltar salta sozinho e permite anular, Desativado não faz nenhuma das duas. Nunca salta sozinho num grupo SyncPlay. A partir do item seguinte.
settings-skip-preview-unset = perguntar
settings-skip-commercial = Anúncios
settings-skip-commercial-description = Perguntar mostra um botão para saltar, Saltar salta sozinho e permite anular, Desativado não faz nenhuma das duas. Nunca salta sozinho num grupo SyncPlay. A partir do item seguinte.
settings-skip-commercial-unset = perguntar
settings-skip-credits = Créditos
settings-skip-credits-description = Perguntar mostra um botão para saltar quando não há episódio seguinte para propor. Saltar vai para o fim dos créditos, o que reproduz o episódio seguinte. Desativado deixa a proposta ao cartão do episódio seguinte. A partir do item seguinte.
settings-skip-credits-unset = desativado
settings-skip-ask = Perguntar
settings-skip-skip = Saltar
settings-skip-off = Desativado
settings-bitrate = Taxa de bits máxima de transmissão
settings-bitrate-description = Os vídeos acima desta taxa de bits são transcodificados pelo servidor. Reduza-a para ligações lentas. Automática mede a ligação antes de reproduzir (no máximo a cada 10 minutos) e usa 80% dela, mantendo o limite para quando for desativada. Aplica-se quando o item seguinte começar.
settings-bitrate-unset = sem limite
settings-bitrate-auto-measured = Automática (medida)
settings-bitrate-auto = Automática
settings-bitrate-unlimited = Sem limite
settings-cast-bitrate = Taxa de bits do Chromecast
settings-cast-bitrate-description = A taxa máxima a que um Chromecast ou uma Google TV reproduz quando recebe uma transmissão; o servidor transcodifica tudo o que estiver acima. Automática deixa a decisão à TV, que mede a sua ligação. É enviada com o comando seguinte para a TV, que a mantém até ser alterada.
settings-cast-bitrate-unset = automática
settings-player = Leitor
settings-player-description = O Media3 reproduz com os descodificadores do próprio Android, mantém o HDR e gasta menos bateria. O mpv reproduz mais tipos de ficheiros e mostra as legendas com estilo (ASS) como foram feitas. Aplica-se quando o item seguinte começar.
settings-player-unset = Media3
settings-hevc = Pedir HEVC quando o servidor transcodificar
settings-hevc-description = O HEVC precisa de metade da largura de banda do H.264 para a mesma imagem, mas é muito mais difícil de codificar pelo servidor. Usado apenas se o servidor o permitir (Painel › Reprodução › Transcodificação). Aplica-se quando o item seguinte começar.
settings-hevc-unset = desativado
settings-audio-device = Dispositivo de saída
settings-audio-device-description = Onde o som é reproduzido. Se o dispositivo escolhido não existir quando um vídeo começar, o som sai pelo automático. Aplica-se quando o item seguinte começar.
settings-audio-device-unset = Automático
settings-audio-device-auto = Automático
settings-audio-device-missing = { $name } (não encontrado)
settings-audio-channels = Canais
settings-audio-channels-description = Quantos canais vão para o dispositivo. O automático usa o que o sistema diz que o dispositivo aceita (estéreo quando não o sabe dizer). Escolha 5.1 ou 7.1 para um sistema surround que o mpv toma por estéreo, ou Estéreo para misturar tudo em dois canais. Aplica-se quando o item seguinte começar.
settings-audio-channels-unset = Automático
settings-audio-channels-auto = Automático
settings-audio-channels-stereo = Estéreo
settings-passthrough-ac3 = Passar AC-3 diretamente
settings-passthrough-ac3-description = Envia o Dolby Digital ao recetor tal como está, para ele o descodificar, em vez de o descodificar aqui. Precisa de um recetor em HDMI ou S/PDIF que aceite o formato. Aplica-se quando o item seguinte começar.
settings-passthrough-eac3 = Passar E-AC-3 diretamente
settings-passthrough-eac3-description = Envia o Dolby Digital Plus ao recetor tal como está. Precisa de um recetor que o aceite por HDMI. Um vídeo transcodificado também mantém o E-AC-3. Aplica-se quando o item seguinte começar.
settings-passthrough-dts = Passar DTS diretamente
settings-passthrough-dts-description = Envia o DTS (o núcleo, não o DTS-HD) ao recetor tal como está. Precisa de um recetor em HDMI ou S/PDIF que o aceite. Aplica-se quando o item seguinte começar.
settings-passthrough-dts-hd = Passar DTS-HD diretamente
settings-passthrough-dts-hd-description = Envia o DTS-HD Master Audio ao recetor tal como está. Precisa de um recetor e de uma ligação HDMI que o aceitem. Aplica-se quando o item seguinte começar.
settings-passthrough-truehd = Passar TrueHD diretamente
settings-passthrough-truehd-description = Envia o Dolby TrueHD ao recetor tal como está. Precisa de um recetor e de uma ligação HDMI que o aceitem. Aplica-se quando o item seguinte começar.
settings-passthrough-unset = desativado
settings-audio-exclusive = Modo exclusivo
settings-audio-exclusive-description = Fica com o dispositivo de áudio só para esta aplicação enquanto reproduz, o que a passagem direta e a saída sem alterações costumam exigir. Os outros programas ficam sem som entretanto. Só algumas saídas o têm (WASAPI no Windows, PipeWire e CoreAudio nos outros). Aplica-se quando o item seguinte começar.
settings-audio-exclusive-unset = desativado
settings-subtitles-note = O aspeto das legendas de texto como as SRT; as legendas com estilo (ASS) mantêm o seu aspeto e só mudam de tamanho. O menu de definições do leitor também muda o tamanho durante a reprodução.
settings-subtitle-tracks-note = Defina os idiomas de legendas para este dispositivo em Idiomas de reprodução.
settings-subtitle-color = Cor
settings-subtitle-color-description = Das legendas de texto. Aplica-se quando o item seguinte começar.
settings-subtitle-color-unset = branco
settings-color-white = Branco
settings-color-yellow = Amarelo
settings-subtitle-style = Estilo
settings-subtitle-style-description = Um contorno, ou uma caixa escura translúcida, atrás das legendas de texto. Aplica-se quando o item seguinte começar.
settings-subtitle-style-unset = contorno
settings-style-outline = Contorno
settings-style-box = Caixa escura
settings-subtitle-size = Tamanho
settings-subtitle-size-description = Partilhado com o menu de definições do leitor. Chega de imediato ao gestor de reprodução, por isso uma sessão em curso muda com ele.
settings-subtitle-size-unset = 100 %
settings-subtitle-sync = Sincronização de legendas
settings-subtitle-sync-description = O Tabbyfin suporta o LAPSE, um plugin opcional do Jellyfin que corrige o sincronismo das legendas. As sincronizações começam no leitor ou no menu de um item; os motores, a confiança e a sincronização em lote ficam no painel do plugin.
settings-subtitle-sync-checking = A verificar…
settings-subtitle-sync-available = Disponível
settings-subtitle-sync-no-access = Sem acesso
settings-subtitle-sync-missing = Plugin não instalado
settings-subtitle-sync-failed = A verificação falhou
settings-subtitle-sync-check-again = Verificar novamente
settings-subtitle-sync-guide = Guia de instalação do LAPSE
settings-subtitle-sync-guide-description = Como instalar o plugin e permitir a sincronização de legendas à sua conta.
settings-subtitle-sync-guide-open = Abrir o guia
settings-intro-skipper = Intro Skipper
settings-intro-skipper-description = O Tabbyfin já usa os segmentos de media do Intro Skipper para Saltar a introdução e Saltar os créditos, por isso não há nada para ativar aqui. Quando saltar define-se em Este dispositivo, em Reprodução.
settings-intro-skipper-checking = A verificar…
settings-intro-skipper-available = Disponível
settings-intro-skipper-missing = Plugin não instalado
settings-intro-skipper-not-active = Inativo
settings-intro-skipper-admin = Requer administrador
settings-intro-skipper-failed = A verificação falhou
settings-intro-skipper-refresh = Atualizar o estado do Intro Skipper
settings-intro-skipper-open = Abrir o Jellyfin
settings-intro-skipper-guide = Guia de instalação do Intro Skipper
settings-intro-skipper-guide-description = Como instalar o plugin. O Intro Skipper atual requer o Jellyfin 12.4 ou mais recente.
settings-intro-skipper-guide-open = Abrir o guia
settings-subtitle-sync-auto-select = Selecionar automaticamente a legenda corrigida
settings-subtitle-sync-auto-select-description = Muda para a faixa corrigida depois de uma sincronização e lembra-a para a próxima reprodução. Desligado, deixa a faixa atual como está; a lista atualizada mostra a nova faixa para escolher.
settings-subtitle-sync-auto-select-unset = ativado
settings-subtitle-sync-reset-delay = Repor o atraso manual das legendas após sincronizar
settings-subtitle-sync-reset-delay-description = Um atraso manual compensava o sincronismo do ficheiro antigo, por isso é limpo quando a faixa corrigida é selecionada. O atraso do áudio é sempre mantido.
settings-subtitle-sync-reset-delay-unset = ativado
settings-wifi-only = Transferir apenas por Wi-Fi
settings-wifi-only-description = Em dados móveis, as transferências esperam pelo Wi-Fi, e uma em curso para e continua de onde estava assim que o Wi-Fi volta. Aplica-se de imediato.
settings-wifi-only-unset = ativado
settings-downloads-folder = Pasta das transferências
settings-downloads-folder-description = A pasta da aplicação no armazenamento partilhado do telemóvel. Desinstalar a aplicação elimina-a.
settings-image-cache = Cache de imagens
settings-image-cache-description = Os cartazes e os fundos ficam guardados aqui e voltam a carregar quando as páginas os pedem outra vez.
settings-logs = Registos
settings-logs-description = É escrito um ficheiro de registo por dia. Anexe-o aos relatórios de erros.
settings-version = Versão
settings-check-for-updates = Avisar-me quando sair uma nova versão
settings-check-for-updates-description = Verifica as versões do GitHub uma vez por dia, quando a aplicação arranca.
settings-check-for-updates-unset = ativado
settings-user = Utilizador
settings-server = Servidor
settings-address = Endereço
settings-server-version = Versão do Jellyfin
settings-languages-note = O Jellyfin usa estes idiomas quando este dispositivo não tem uma predefinição própria em Idiomas de reprodução, e nas outras aplicações. Os menus do leitor mudam as faixas durante a reprodução. A partir do item seguinte.
settings-audio-language = Idioma do áudio
settings-audio-language-description = A faixa de áudio neste idioma, quando o ficheiro a tem.
settings-play-default-audio = Reproduzir a faixa de áudio predefinida
settings-play-default-audio-description = A faixa que o ficheiro marca como predefinida, seja qual for o idioma.
settings-remember-audio = Memorizar a faixa de áudio que escolho
settings-remember-audio-description = Uma faixa escolhida manualmente é escolhida outra vez para os episódios seguintes da série.
settings-subtitle-language = Idioma das legendas
settings-subtitle-language-description = O idioma que o modo de legendas procura.
settings-subtitle-mode = Modo de legendas
settings-subtitle-mode-description = Que legendas se ativam sozinhas. Predefinido: as que o ficheiro marca como predefinidas ou forçadas. Inteligente: as do idioma das legendas quando o áudio é noutro. Apenas forçadas: só as forçadas. Sempre: as do idioma das legendas, seja qual for o áudio. Nenhum: nenhumas até se escolher uma.
settings-mode-default = Predefinido
settings-mode-smart = Inteligente
settings-mode-only-forced = Apenas forçadas
settings-mode-always = Sempre
settings-mode-none = Nenhum
settings-remember-subtitles = Memorizar as legendas que escolho
settings-remember-subtitles-description = As legendas escolhidas manualmente, ou desativadas, são escolhidas outra vez para os episódios seguintes da série.
settings-hide-played-in-latest = Deixar de fora os itens vistos em Recentes
settings-hide-played-in-latest-description = As linhas Recentes de Início mostram apenas o que ainda não viu. Início volta a carregar ao guardar.
settings-home-sections-note = As secções que Início mostra, e as bibliotecas nelas, seguem o seu perfil Jellyfin (Definições › Início no cliente web).
settings-no-match = Nenhuma definição corresponde a “{ $query }”.
settings-kept-on-device = Guardadas neste computador, para todas as contas aqui com sessão iniciada.
settings-kept-in-integrations = Plugins opcionais ligados a este servidor Jellyfin.
settings-kept-in-account = Guardadas na conta de { $user } no servidor, para que o cliente web e outras aplicações Jellyfin as partilhem.
settings-kept-in-account-on = Guardadas na conta de { $user } em { $server }, para que o cliente web e outras aplicações Jellyfin as partilhem.
settings-saving = A guardar…
settings-saved-to-server = Guardadas no servidor
settings-signed-in-as = Sessão iniciada como { $user } em { $server }
settings-key-config = { $key } no ficheiro de configuração
settings-key-config-unset = { $key } no ficheiro de configuração · não definido: { $unset }
settings-key-profile = { $key } no seu perfil Jellyfin
settings-preview = Pré-visualização · { $name }
settings-preview-show = Série de exemplo
settings-preview-subtitle = É assim que ficam as suas legendas.
settings-reset-default = Repor o valor predefinido
settings-reset-default-tooltip = Repor o valor predefinido: { $default }
settings-on = Ativado
settings-off = Desativado
settings-clear = Limpar
settings-open-folder = Abrir pasta
settings-image-cache-cleared = Cache de imagens limpa.
settings-image-cache-failed = Não foi possível limpar a cache de imagens. Feche o que estiver a usar a pasta e tente novamente.
settings-logs-folder-failed = Não foi possível abrir a pasta dos registos ({ $path }).
settings-save-failed = Não foi possível guardar as suas definições no servidor. Voltaram a estar como o servidor as tem.
settings-config-save-failed = Não foi possível guardar esta definição neste dispositivo. Verifique se a pasta das definições aceita escrita e tem espaço livre.
settings-load-failed = Não foi possível carregar as suas definições do servidor.
settings-loading = A carregar as suas definições do servidor…
settings-retry = Tentar novamente
settings-any-language = Qualquer idioma

## shell

shell-home = Início
shell-libraries = Bibliotecas
shell-back = Voltar
shell-settings = Definições
shell-syncplay = Ver em conjunto (SyncPlay)
shell-search = Pesquisar
shell-search-page = Pesquisar { $page }
shell-clear-search = Limpar pesquisa
menu-filter = Filtrar
menu-no-matches = Nada corresponde a “{ $search }”.
shell-account-on = { $name } em { $server }
shell-downloads = Transferências
shell-add-account = Adicionar conta…
shell-switch-user = Mudar de utilizador
shell-more-tabs = Mais
shell-authorise-device = Autorizar um dispositivo…
shell-sign-out = Terminar sessão

shell-syncplay-title = Ver em conjunto
shell-syncplay-description = Reproduza em sincronia com outras pessoas neste servidor.
shell-syncplay-empty = Não há ninguém a ver em conjunto neste momento.
shell-syncplay-join-section = Juntar-se a um grupo
shell-syncplay-new-group = Novo grupo
shell-syncplay-anything = Tudo o que reproduzir agora é reproduzido para todos aqui.
shell-syncplay-leave = Sair do grupo
shell-syncplay-join-label = Juntar-se a { $group }, com { $people }
shell-syncplay-join = Juntar-se
shell-people-nobody = ainda ninguém
shell-people-and = { $others } e { $last }
shell-group-status-playing = A reproduzir
shell-group-status-waiting = A aguardar por todos
shell-group-status-paused = Em pausa
shell-group-status-idle = Nada a reproduzir
shell-group-subtitle = { $people } · { $status }
shell-group-watching = A ver · { $count }
shell-group-you = eu
shell-queue = Fila
shell-queue-repeat-off = Repetição desativada
shell-queue-repeat-all = A repetir a fila
shell-queue-repeat-one = A repetir um
shell-queue-shuffle-on = Baralhar ativado
shell-queue-shuffle-off = Baralhar desativado
shell-queue-playing = { $name }, a reproduzir
shell-queue-remove = Remover (Delete)
shell-new-group-name = Grupo de { $user }

shell-offline = Sem ligação
shell-offline-hint = Não é possível contactar o servidor. As suas transferências estão aqui e a aplicação continua a tentar.

shell-update-message = Já saiu a versão { $version } (esta é a { $current }).
shell-update-title = Atualização disponível
shell-update-download = Transferir
shell-back-online = A ligação ao servidor voltou.

shell-toast-close = Fechar
shell-toast-information = Informação
shell-toast-success = Sucesso
shell-toast-error = Erro

shell-error-invalid-url = Esse não parece ser um endereço de servidor válido.
shell-error-timeout = O servidor demorou demasiado tempo a responder.
shell-error-connect = Não foi possível contactar o servidor. Verifique o endereço e a ligação.
shell-error-broken = A ligação ao servidor foi interrompida. Pode estar a reiniciar.
shell-error-starting = O servidor ainda está a arrancar.
shell-error-expired = A sua sessão expirou. Inicie sessão novamente.
shell-error-forbidden = Esta conta não tem permissão para isso.
shell-error-not-found = O servidor não encontrou o que foi pedido.
shell-error-decode = O servidor enviou uma resposta que esta aplicação não compreende.
shell-error-stalled = O servidor não enviou nada durante 30 segundos.
shell-error-socket = A ligação em tempo real ao servidor falhou.
shell-error-status = O servidor devolveu um erro ({ $status }).

login-cancel = Cancelar
login-use-another-server = Usar outro servidor
login-min-version = Funciona com o Jellyfin { $version } ou mais recente
login-back-to-account = Voltar à sua conta
login-quick-connect-title = Aprovar este início de sessão
login-quick-connect-subtitle = Introduza este código no Quick Connect de uma aplicação Jellyfin em que tenha sessão iniciada.
login-to-server = Iniciar sessão em { $server }
login-server-line = Jellyfin { $version } em { $host }
login-welcome-back = Olá de novo
login-welcome-back-subtitle = Escolha uma conta para continuar a ver.
login-welcome = Bem-vindo ao Tabbyfin
login-welcome-subtitle = Vamos encontrar o seu servidor Jellyfin.
login-address-required = Introduza o endereço do servidor.
login-username-required = Introduza o nome de utilizador.
login-wrong-credentials = Nome de utilizador ou palavra-passe incorretos.
login-quick-connect-off = O Quick Connect está desativado neste servidor.
login-quick-connect-expired = O código do Quick Connect expirou. Tente novamente.
login-reconnect = A sessão será retomada automaticamente assim que o servidor responder.
login-remove-account = Remover esta conta
login-server-address = Endereço do servidor
login-other-server = Ou ligue-se a outro servidor
login-found-servers = Servidores encontrados na sua rede
login-found-server = { $name } em { $address }
login-address-hint = jellyfin.example.com ou 192.168.1.10:8096
login-connect = Ligar
login-username = Nome de utilizador
login-password = Palavra-passe
login-hide-password = Ocultar palavra-passe
login-show-password = Mostrar palavra-passe
login-sign-in = Iniciar sessão
login-quick-connect = Usar Quick Connect
login-waiting-approval = A aguardar aprovação…
login-no-version = O servidor não indicou a versão.
login-version-too-old = Este servidor tem o Jellyfin { $version }. O Tabbyfin precisa da versão { $needed } ou mais recente.
login-server-starting = O servidor está a arrancar. A aguardar…
login-not-jellyfin = Esse endereço não parece ser um servidor Jellyfin.
login-error-certificate = O certificado do servidor não é de confiança. Verifique o endereço ou o certificado no servidor.
login-unencrypted-title = Ligar sem encriptação?
login-unencrypted-notice = Este servidor não respondeu por HTTPS, por isso a palavra-passe e o que vê seguiriam sem encriptação. É habitual num servidor da sua própria rede e um risco em qualquer outro lado.
login-connect-anyway = Ligar mesmo assim
login-unreachable = Não foi possível contactar o servidor.

dialog-sharing = Todos neste servidor podem vê-la
dialog-delete-note = A lista de reprodução é removida do servidor para todos com quem está partilhada. O que está nela fica nas suas bibliotecas.
dialog-added = Adicionado a { $name }.
dialog-created = Lista de reprodução { $name } criada.
dialog-save-queue = Guardar a fila como lista de reprodução
dialog-save-queue-count = { $count ->
    [one] Uma lista com { $count } item: o que está a reproduzir e o que está na fila.
   *[other] Uma lista com { $count } itens: o que está a reproduzir e o que está na fila.
    }
dialog-already-there = { $item } já está em { $name }.
dialog-cant-change = Não pode alterar { $name }; pertence a outra pessoa.
dialog-add-to-playlist = Adicionar à lista de reprodução
dialog-add-subtitle = Escolha uma das suas listas de reprodução ou escreva um nome para criar uma nova.
dialog-loading-playlists = A carregar listas de reprodução…
dialog-no-playlist-named = Nenhuma lista de reprodução tem esse nome.
dialog-no-playlists = Ainda não tem listas de reprodução. Escreva um nome para criar uma.
dialog-edit-playlist = Editar lista de reprodução
dialog-name = Nome
dialog-checking-sharing = A verificar quem a pode ver…
dialog-save = Guardar
dialog-deleted = { $name } eliminada.
dialog-delete-forbidden = { $name } pertence a outra pessoa e não pode ser eliminada.
dialog-authorise-title = Autorizar um dispositivo
dialog-authorise-note = Introduza o código que o outro dispositivo mostra no Quick Connect. O dispositivo iniciará sessão como { $name }.
dialog-authorise-code = Código
dialog-authorise = Autorizar
dialog-authorise-done = O dispositivo iniciou sessão.
dialog-authorise-wrong = Esse código não está certo ou expirou. Verifique o outro dispositivo e tente novamente.
dialog-authorise-off = O Quick Connect está desativado neste servidor.
dialog-authorise-failed = Não foi possível autorizar esse código. Pode já ter sido utilizado.
dialog-delete-title = Eliminar “{ $name }”?
dialog-delete = Eliminar
dialog-new-playlist = Nova lista de reprodução “{ $name }”
dialog-row-label = { $name }, { $detail }
dialog-item-count = { $count ->
    [one] { $digits } item
   *[other] { $digits } itens
  }
dialog-playlist-forbidden = Esta lista de reprodução pertence a outra pessoa; não pode ser alterada.

## downloads-and-casting

# As transferências, e o aviso que a plataforma mostra delas (a notificação do Android).
downloads-title = Transferências
downloads-on-device = Neste dispositivo
downloads-delete = Eliminar
downloads-pause = Pausar
downloads-resume = Retomar
downloads-summary-space = { $count ->
    [one] { $count } item
   *[other] { $count } itens
    } · { $size } neste dispositivo · { $free } livres
downloads-summary-size = { $count ->
    [one] { $count } item
   *[other] { $count } itens
    } · { $size } neste dispositivo
downloads-percent = { $percent }%
downloads-percent-left = { $percent }% · { $time }
downloads-time-minutes = { $count } min
downloads-time-seconds = { $count } s
downloads-empty = Ainda não há nada transferido. Transfira um filme ou um episódio a partir da respetiva página ou do menu.
downloads-summary-done = { $count ->
    [one] { $count } transferido, { $size }
   *[other] { $count } transferidos, { $size }
  }
downloads-summary-coming = { $count } por transferir
downloads-summary-failed = { $count ->
    [one] { $count } falhou
   *[other] { $count } falharam
  }
downloads-status-waiting-wifi = À espera de Wi-Fi
downloads-status-waiting = Em fila
downloads-status-paused = Em pausa
downloads-status-progress = { $done } de { $total } · { $percent }%
downloads-status-so-far = { $done } até agora
downloads-status-failed = Falhou: { $message }
downloads-action-play = Reproduzir
downloads-action-remove = Remover transferência
downloads-action-retry = Tentar transferir novamente
downloads-action-remove-queued = Remover das transferências
downloads-action-cancel = Cancelar transferência
downloads-activity-waiting-wifi = À espera de Wi-Fi
downloads-activity-downloading = A transferir
downloads-activity-to-come = { $count ->
    [one] Falta { $count } transferência
   *[other] Faltam { $count } transferências
  }
downloads-activity-progress = { $done } de { $total }
downloads-activity-so-far = { $done } até agora
downloads-activity-more = mais { $count } por transferir
downloads-toast-downloaded = Transferido: { $title }
downloads-toast-failed = Não foi possível transferir { $title }: { $message }
downloads-error-not-downloadable = Este item não pode ser transferido a partir deste servidor.
downloads-error-not-media = Só é possível transferir vídeos e as séries e temporadas que os contêm.
downloads-error-stopped = a transferência parou inesperadamente
downloads-error-folder = não foi possível criar a pasta: { $error }
downloads-error-no-media = o servidor não devolveu nenhum ficheiro reproduzível
downloads-error-write-item = não foi possível escrever { $file }: { $error }
downloads-error-open = não foi possível abrir o ficheiro: { $error }
downloads-error-restart = não foi possível recomeçar o ficheiro: { $error }
downloads-error-continue = não foi possível continuar o ficheiro: { $error }
downloads-error-write = não foi possível escrever o ficheiro: { $error }
downloads-error-partial = recebidos { $done } de { $total } bytes
downloads-error-finish = não foi possível concluir o ficheiro: { $error }
downloads-error-no-space = não há espaço livre suficiente: são necessários { $needed } e há { $free } livres

# A transmissão: o painel, a barra e os avisos.
cast-title = Transmissão
cast-status-casting = A transmitir
cast-status-reconnecting = A religar
cast-panel-title = Transmitir para uma TV
cast-panel-note = Reproduza num Chromecast ou Google TV nesta rede. É a TV que reproduz; esta aplicação serve de comando.
cast-looking = A procurar TVs nesta rede…
cast-section-network = Nesta rede
cast-device-casting = { $device }, a transmitir
cast-device-reconnect = Voltar a ligar a { $device }
cast-device-cast = Transmitir para { $device }
cast-device-running = O Jellyfin está a funcionar
cast-device-group = Grupo
cast-stop = Parar a transmissão
cast-disconnect-leave = Desligar e deixar a reproduzir
cast-back-10s = Recuar 10 s
cast-forward-10s = Avançar 10 s
cast-volume = Volume da TV
cast-stop-join-title = Parar a transmissão para se juntar?
cast-stop-create-title = Parar a transmissão para criar um grupo?
cast-stop-note = Um grupo SyncPlay reproduz aqui, em sintonia com os outros, por isso a transmissão para { $device } termina. O que está a reproduzir também termina.
cast-bar-label-on = { $name }, em { $device }
cast-bar-label-reconnecting = { $name }, a restabelecer a ligação a { $device }
cast-bar-play = Reproduzir
cast-bar-pause = Pausar
cast-bar-reconnecting = A restabelecer a ligação a { $device }…
cast-bar-series = { $series } · em { $device }
cast-bar-on = em { $device }
cast-button = Transmitir para uma TV
cast-button-casting = A transmitir (transmitir para uma TV)
cast-button-off-in-group = Transmitir para uma TV (indisponível num grupo SyncPlay)
cast-toast-casting = A transmitir para { $device }
cast-toast-play-failed = A TV não conseguiu reproduzir isto ({ $code }).
cast-toast-unreachable = A TV não conseguiu chegar ao servidor em { $address }. É preciso um endereço a que a TV consiga chegar nesta rede.
cast-toast-lost = Perdeu-se a ligação a { $device }.
cast-toast-stopped = { $device } deixou de transmitir.
cast-toast-leave-group = Saia do grupo SyncPlay para transmitir para uma TV.
cast-error-connect = Não foi possível ligar a { $device }.
cast-error-launch = { $device } não conseguiu iniciar o Jellyfin.
cast-error-wrong-app = { $device } iniciou uma aplicação que não é o recetor do Jellyfin.
cast-unknown-error = erro desconhecido

# O SyncPlay: as atualizações do grupo, como avisos.
syncplay-joined = Juntou-se ao grupo SyncPlay { $group }
syncplay-left = Saiu de { $group }
syncplay-gone = Esse grupo SyncPlay já não existe.
syncplay-no-access = Alguém no grupo não tem acesso a este item.
syncplay-user-joined = { $user } juntou-se ao grupo
syncplay-user-left = { $user } saiu do grupo
syncplay-error = SyncPlay: { $message }
syncplay-load-failed = Não foi possível carregar o item do grupo: { $message }

item-search-subtitles = Procurar legendas…
player-search-subtitles = Procurar legendas…
subtitle-search-title = Procurar legendas
subtitle-search-language = Idioma
subtitle-search-searching = A procurar…
subtitle-search-none = Não foram encontradas legendas em { $language }. Se uma pesquisa nunca encontrar nenhuma, o servidor pode não ter um fornecedor de legendas configurado; um administrador pode adicionar um, como o Open Subtitles, nos plugins do painel de controlo.
subtitle-search-forbidden = A sua conta não tem permissão para procurar legendas.
subtitle-search-downloading = A transferir…
subtitle-search-added = Legenda adicionada
subtitle-search-not-downloaded = O servidor não conseguiu transferir essa legenda. Experimente outra.
subtitle-search-exact = Correspondência exata
subtitle-search-downloads = { $count ->
    [one] { $digits } transferência
   *[other] { $digits } transferências
  }
subtitle-search-rating = Classificação { $rating }
subtitle-search-row-label = { $name }, { $detail }

subtitle-sync-entry = Sincronizar legenda…
subtitle-sync-title = Sincronizar legenda
subtitle-sync-loading = A carregar legendas…
subtitle-sync-none = Este item não tem legendas no servidor.
subtitle-sync-unavailable = O Tabbyfin suporta a sincronização de legendas através do plugin LAPSE para Jellyfin, mas este não está instalado neste servidor. Peça a um administrador que o instale.
subtitle-sync-setup-guide = Guia de instalação do LAPSE
subtitle-sync-forbidden = A sua conta não tem permissão para sincronizar legendas.
subtitle-sync-track = Legenda { $number }
subtitle-sync-unsupported = Não suportada
subtitle-sync-submit = Sincronizar
subtitle-sync-working = A sincronizar a legenda…
subtitle-sync-review = O LAPSE criou um ficheiro candidato mas não conseguiu confirmar a sincronização. Reveja-o no painel do LAPSE antes de o utilizar.
subtitle-sync-failed = O LAPSE não conseguiu sincronizar esta legenda.
subtitle-sync-not-changed = O LAPSE deixou esta legenda sem alterações e não há nenhum ficheiro corrigido para utilizar.
subtitle-sync-no-verdict = O LAPSE não indicou o seu nível de confiança, por isso o Tabbyfin não vai aplicar o resultado. Atualize o plugin LAPSE ou reveja a sincronização no painel do LAPSE.
subtitle-sync-engine-missing = O motor do LAPSE não está instalado. Peça ao administrador do servidor para o instalar no painel do LAPSE.
subtitle-sync-missing-track = O LAPSE sincronizou a legenda, mas o Jellyfin ainda não apresenta a faixa corrigida.
subtitle-sync-unchanged = A legenda já está sincronizada
subtitle-sync-added = Legenda sincronizada adicionada
subtitle-sync-other-version = Legenda sincronizada adicionada a outra versão
player-position = Posição
settings-subtitle-position = Posição
settings-subtitle-position-description = A que altura do ecrã ficam as legendas. Partilhada com o menu de definições do leitor. Chega de imediato ao gestor de reprodução, por isso uma sessão em curso muda com ela.
settings-subtitle-position-unset = Em baixo
settings-subtitle-position-bottom = Em baixo
settings-subtitle-position-raised = { $percent } % mais acima
