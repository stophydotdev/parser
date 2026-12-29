use stophy_parser::ParseOptions;

use super::markdown;

fn check(html: &str, url: &str, kept: &'static str, dropped: &'static str) {
    let options = ParseOptions {
        base_url: Some(url.into()),
        ..ParseOptions::default()
    };
    let converted = markdown(html, options);
    let lines = |text: &'static str| text.lines().map(str::trim).filter(|line| !line.is_empty());
    let mut from = 0;
    for line in lines(kept) {
        let at = converted[from..]
            .find(line)
            .unwrap_or_else(|| panic!("{line:?} missing or out of order in {url}:\n{converted}"));
        from += at + line.len();
    }
    for phrase in lines(dropped).flat_map(|line| line.split('|').map(str::trim)) {
        assert!(
            !converted.contains(phrase),
            "{phrase:?} kept in {url}:\n{converted}"
        );
    }
}

#[test]
fn bulletin_boards_keep_every_post_in_order_without_its_furniture() {
    check(
        include_str!("../fixtures/html/xenforo.html"),
        "https://kitchen.example/threads/season-cast-iron.4211/",
        "# Best way to season
         flea market
         Flaxseed oil
         These helped me most:
         [Which oils to use]
         [The whole cast iron guide]
         egg slid",
        "Joined | Messages | Well-known member | Like | Report | pan_fan said
         Last edited | Similar threads | Next | Community platform",
    );
    check(
        include_str!("../fixtures/html/xenforo1.html"),
        "https://pondkeepers.example/threads/pond-turned-green.9021/",
        "# Garden pond turned green
         pea soup
         algae bloom
         Ordered one",
        "Joined: | New Member | Messages: | May 3, 2015 | Discussion in
         Forum software",
    );
    check(
        include_str!("../fixtures/html/phpbb.html"),
        "https://netboard.example/viewtopic.php?t=812",
        "Router drops Wi-Fi
         around eight
         neighbour's network
         Channel 11 was packed",
        "Home Networking Board | Posts: | Joined: | Newbie | Quote | Post Reply
         3 posts | OpenWrt | Quick Reply | Return to | Powered by",
    );
    check(
        include_str!("../fixtures/html/invision.html"),
        "https://bakers.example/topic/4410-sourdough-starter-smells-like-nail-polish/",
        "# Sourdough starter smells
         sharply of acetone
         Just hungry",
        "14 posts | Moderators | Quote | Report | Join the conversation
         Popular Contributors | Powered by",
    );
    check(
        include_str!("../fixtures/html/vbulletin.html"),
        "https://hatchclub.example/forums/showthread.php?t=55",
        "Timing belt interval on a 2004 hatchback
         mechanic wants
         interference engine",
        "Join Date | Senior Member | Moderator | Reply | Thanks: 2 | stock everything
         one of them running | #1 | PM | Powered by",
    );
}

#[test]
fn discourse_and_stack_exchange_keep_every_post_in_order_without_its_furniture() {
    check(
        include_str!("../fixtures/html/discourse.html"),
        "https://lang.example/t/borrow-checker-loop-push/77031",
        "# [Borrow checker rejects
         borrowed as immutable
         items.push(*first);
         Copy the value out
         These pages explain it:
         [Borrowing]
         [Vec::push]
         That fixed it",
        "Likes | preview card | Related topics | Powered by",
    );
    check(
        include_str!("../fixtures/html/stackexchange.html"),
        "https://shellqa.example/questions/7781/why-does-my-script-print-an-empty-line",
        "# [Why does my shell script
         prints a blank line
         your login shell
         Also quote it",
        "Up vote | asked | answered | Share | Improve this | Follow | Show us how
         Add a comment | Your Answer | Related | Hot Network | 88.1k",
    );
}

#[test]
fn link_boards_keep_the_story_and_every_comment() {
    check(
        include_str!("../fixtures/html/hackernews.html"),
        "https://news.ycombinator.com/item?id=40",
        "[A tiny SQLite extension
         212 points by [trigram]
         [5 hours ago]
         [87 comments]
         [ada]
         900 ms to 30 ms
         a third the size
         https://fuzzy.example/bench
         accented characters",
        "reply | next | parent | More | Guidelines
         login",
    );
    check(
        include_str!("../fixtures/html/reddit.html"),
        "https://old.reddit.example/r/keyboards/comments/abc123/quietest_switch/",
        "quietest mechanical switch
         submitted 6 hours ago by [clacky]
         blue switches
         41 points
         Silent linears
         feel mushy",
        "permalink | embed | save | give award | reply | share
         crosspost | enthusiasts | User Agreement",
    );
    check(
        include_str!("../fixtures/html/slashdot.html"),
        "https://tech.slashdot.org/story/24/03/11/1942/library-catalog-plain-text",
        "one plain text file per book
         grep in their head
         wrong encoding",
        "Reply to This | Share | Score: | Insightful | wmeyer | Trademarks",
    );
}

#[test]
fn a_front_page_keeps_who_posted_each_story_when_its_points_and_comments() {
    check(
        include_str!("../fixtures/html/hackernews-front.html"),
        "https://news.ycombinator.com/",
        "[Time to DeClaude](https://de-claude.net/)
         939 points by [hdjY28]
         [3 hours ago]
         [201 comments]
         [Linux man-pages
         515 points by [LawnGnome]
         [241 comments]",
        "login | newest | submit | Guidelines | More | Search",
    );
}

#[test]
fn product_pages_keep_the_details_and_drop_reviews_and_other_products() {
    check(
        include_str!("../fixtures/html/shop.html"),
        "https://ridge.example/products/trail-runner-3",
        "# Trail Runner 3
         $129.00 USD
         6 mm drop
         Weight: 280 g
         | Lugs | 4 mm |",
        "Free shipping | 212 reviews | Add to cart | Share | You may also like | Merino
         Customer reviews | muddy | Recently viewed | email list",
    );
    check(
        include_str!("../fixtures/html/magento.html"),
        "https://hearth.example/cast-iron-dutch-oven-5-5-qt.html",
        "# Cast Iron Dutch Oven 5.5 qt
         $84.95
         DO-55-BLK
         self-basting lid
         | Capacity | 5.5 qt |",
        "Sign In | 38 Reviews | 92% | Qty | Add to Cart | Bread every week
         Related Products | Lid Lifter | 7 qt | Newsletter",
    );
}
