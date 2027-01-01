package io.github.lgpy.tabbyfin.pages

import androidx.compose.runtime.Composable
import io.github.lgpy.tabbyfin.bridge.ItemPage as ItemPageData
import io.github.lgpy.tabbyfin.load
import io.github.lgpy.tabbyfin.pages.item.ItemPageContent
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.Pulls

/** A film, a show, a season, an episode, a collection or a playlist. */
@Composable
fun ItemPage(id: String) {
    val page = load("item:$id") { itemPage(id) }
    val data: ItemPageData? = page.value
    when {
        data == null -> page.problem?.let { Failed(it, page::retry) } ?: Loading()
        else -> Pulls(page::refresh) { ItemPageContent(data, page.answers, page::retry) }
    }
}