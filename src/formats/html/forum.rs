use super::classify::Bound::{Anywhere, Whole};
use super::classify::Keyword;
use super::content::Stat;
use super::parse::{DROPPED, Document, HIDDEN};

/// A forum thread's list of posts. Bits 16 to 22 are the parser's own flags.
pub(super) const THREAD: u32 = 1 << 23;
/// A forum post's furniture: the author card, action bar, signature or a quoted earlier post.
pub(super) const POST_CHROME: u32 = 1 << 24;

/// Class and id names, each a whole token, of thread containers in XenForo, phpBB, Discourse,
/// Invision, vBulletin, Stack Exchange, Hacker News, Reddit and Slashdot.
const THREAD_NAMES: &str = "mainbar block--messages messagelist ctopic fatitem comment-tree \
    page-body commentlisting commentarea thread-content topic-body posts linklisting fhitem-story";

/// Class and id names, each a whole token, of per-post furniture in the same forums.
const POST_NAMES: &str = "message-cell--user message-actionbar message-attribution message-footer \
    message-lastedit message-userextras xfa-gptts-block p-body-sidebar p-body-sidebarcol \
    js-quickreply block-outer messageuserinfo messageuserblock messagedetails dark_postrating \
    extrauserinfo crawler-post-meta post-likes related-topics more-topics__list votecell \
    post-layout--left user-info user-gravatar32 hot-network-questions js-post-menu post-form \
    related sidebar js-comments-container comments-link post-signature ipscomment_author \
    cauthorpane ipscomment_tools ipscomment_meta ipscomment_badges ipssidemenu ipswidget pagetop \
    yclinks morelink subtext comhead votelinks ind onebox bbcodeblock--quote \
    bbcodeblock--expandable postprofile tagline midcol commenttop post-actions post-toolbar \
    reply-button share-button user-signature signature userinfo posthead action-bar side";

/// The names above as classifier keywords, and any name holding `ai-summary`.
pub(super) fn keywords() -> impl Iterator<Item = Keyword> {
    let whole = |names: &'static str, bits| {
        names
            .split_whitespace()
            .map(move |name| (name, Whole, bits))
    };
    whole(THREAD_NAMES, THREAD)
        .chain(whole(POST_NAMES, POST_CHROME))
        .chain([("ai-summary", Anywhere, POST_CHROME)])
}

/// Host name labels that mark a forum, such as `forum` in `forum.example.com`.
const HOST_LABELS: &str =
    "forum forums community discuss discussion users bbs gamefaqs discourse lemmy";

/// Sites that are forums, with their subdomains.
const SITES: &str = "reddit.com stackoverflow.com stackexchange.com quora.com tapatalk.com \
    webhostingtalk.com netmums.com mumsnet.com nairaland.com lobste.rs news.ycombinator.com \
    slashdot.org";

/// Path segments that name a forum or a thread.
const SEGMENTS: &str = "forum forums thread threads topic topics discussion discussions community \
    t questions question comments talk viewtopic.php showthread.php";

/// Whether a lowercase host and path name a forum or a forum thread.
pub(super) fn is_forum_address(host: &str, path: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let named = labels[..labels.len() - 1]
        .iter()
        .any(|label| HOST_LABELS.split_whitespace().any(|known| known == *label));
    let site = SITES.split_whitespace().any(|site| {
        host.strip_suffix(site)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    });
    named
        || site
        || path
            .split('/')
            .any(|segment| SEGMENTS.split_whitespace().any(|known| known == segment))
}

/// The smallest element that holds every visible thread container, when its text is at least
/// half of the page's.
pub(super) fn thread(document: &Document, stats: &[Stat]) -> Option<u32> {
    let nodes = &document.nodes;
    let mut first = None;
    let mut last = 0;
    let mut index = 1;
    while index < nodes.len() {
        let node = nodes[index];
        if node.flags & (HIDDEN | DROPPED) != 0 {
            index = node.end as usize;
            continue;
        }
        if node.flags & THREAD != 0 && stats[index].chars > 0 {
            first.get_or_insert(index as u32);
            last = index as u32;
        }
        index += 1;
    }
    let mut thread = first?;
    while nodes[thread as usize].end <= last {
        thread = nodes[thread as usize].parent;
    }
    (stats[thread as usize].chars * 2 >= super::area::page_text(document, stats, thread))
        .then_some(thread)
}

#[cfg(test)]
mod tests {
    use super::super::classify::{RELATED, signals};
    use super::super::content::stats;
    use super::super::parse::parse;
    use super::super::tag::Tag;
    use super::*;

    #[test]
    fn thread_and_post_names_match_whole_and_add_to_the_general_signals() {
        assert_ne!(signals(b"block block--messages") & THREAD, 0);
        assert_eq!(signals(b"block--messages-list") & THREAD, 0);
        assert_ne!(signals(b"message-cell message-cell--user") & POST_CHROME, 0);
        assert_eq!(
            signals(b"related") & (RELATED | POST_CHROME),
            RELATED | POST_CHROME
        );
    }

    fn thread_text(html: &str) -> Option<String> {
        let document = parse(html, false).unwrap();
        let thread = thread(&document, &stats(&document))? as usize;
        let end = document.nodes[thread].end as usize;
        let words: Vec<&str> = document.nodes[thread..end]
            .iter()
            .filter(|node| node.tag == Tag::Text)
            .flat_map(|node| document.str(node.value).split_whitespace())
            .collect();
        Some(words.join(" "))
    }

    #[test]
    fn the_thread_holds_every_container_and_at_least_half_the_page() {
        let posts = "<h1>Title</h1><div><div class='topic-body'>First post.</div>\
                     <p>Between</p><div class='topic-body'>Second post.</div></div>";
        assert_eq!(
            thread_text(posts).as_deref(),
            Some("First post. Between Second post.")
        );
        let topic = "<div data-controller='topic'><p>Only post.</p></div><footer>Site</footer>";
        assert_eq!(thread_text(topic).as_deref(), Some("Only post."));
        let widget = "<article><p>A long article about rain in the valley and what it means \
                      for the farms downstream this spring.</p></article>\
                      <div class='posts'><a href='/a'>Recent post</a></div>";
        assert_eq!(thread_text(widget), None);
    }
}
