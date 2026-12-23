package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.bridge.CardKind
import androidx.compose.ui.unit.dp
import androidx.compose.ui.Modifier
import androidx.compose.material3.Text
import androidx.compose.foundation.layout.padding
import io.github.lgpy.tabbyfin.ui.tv
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.bridge.NoticeKind
import io.github.lgpy.tabbyfin.bridge.PlayRequest
import io.github.lgpy.tabbyfin.bridge.SessionEvent
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** Runs something on the session from a press, saying so if it fails. */
@Composable
fun rememberDo(): (suspend LiveSession.() -> Unit) -> Unit {
    val scope = rememberCoroutineScope()
    val signed = LocalSigned.current
    val context = LocalContext.current
    return remember(scope, signed) {
        { does ->
            scope.launch {
                try {
                    signed.live.does()
                } catch (problem: BridgeException) {
                    signed.say(problem.words(context))
                }
            }
        }
    }
}

/** Plays an item from where it was left. */
@Composable
fun rememberPlay(): (Card) -> Unit {
    val run = rememberDo()
    return remember(run) { { card -> run { play(PlayRequest(card.id, card.resumeMs, null, null, null)) } } }
}

/** What can be done with an item, from a long press on its card. */
@Composable
fun ItemMenu(card: Card, onClose: () -> Unit) {
    val navigator = LocalNavigator.current
    val run = rememberDo()
    val play = rememberPlay()
    var sheet by remember { mutableStateOf<ItemSheet?>(null) }
    when (sheet) {
        ItemSheet.Playlist -> return PlaylistSheet(card, onClose)
        ItemSheet.Download -> return DownloadSheet(card, onClose)
        null -> Unit
    }
    fun act(does: () -> Unit): () -> Unit = {
        onClose()
        does()
    }
    Sheet(card.title, onClose) {
        if (card.kind == CardKind.EPISODE && card.line.isNotEmpty()) {
            Text(card.line, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp), style = Type.base)
        }
        if (card.playable) {
            val words = if (card.resumeMs != null) R.string.item_resume else R.string.item_play
            ListRow(stringResource(words), act { play(card) }, icon = Icons.PlayArrow, value = card.left)
        }
        ListRow(stringResource(R.string.home_details), act { navigator.open(card) }, icon = Icons.Info)
        ListRow(
            stringResource(if (card.watched) R.string.item_sheet_mark_unwatched else R.string.item_sheet_mark_watched),
            act { run { setWatched(card.id, !card.watched) } },
            icon = if (card.watched) Icons.VisibilityOff else Icons.Visibility,
        )
        ListRow(
            stringResource(if (card.favorite) R.string.item_sheet_remove_favorite else R.string.item_sheet_add_favorite),
            act { run { setFavorite(card.id, !card.favorite) } },
            icon = if (card.favorite) Icons.Favorite else Icons.FavoriteOutline,
        )
        if (card.resumeMs != null) {
            ListRow(stringResource(R.string.item_remove_from_continue), act { run { clearResume(card.id) } }, icon = Icons.Close)
        }
        if (card.playable) {
            ListRow(stringResource(R.string.item_play_next), act { run { enqueue(card.id, true) } }, icon = Icons.QueuePlayNext)
            ListRow(stringResource(R.string.item_add_to_queue), act { run { enqueue(card.id, false) } }, icon = Icons.AddToQueue)
        }
        ListRow(stringResource(R.string.item_sheet_add_to_playlist), { sheet = ItemSheet.Playlist }, icon = Icons.PlaylistAdd)
        if (!tv) ListRow(stringResource(R.string.item_download), { sheet = ItemSheet.Download }, icon = Icons.Download)
    }
}

/** A sheet that takes the menu's place. */
private enum class ItemSheet { Playlist, Download }
