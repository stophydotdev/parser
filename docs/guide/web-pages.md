# Web pages

parser converts HTML you already have. It does not fetch the page or run its scripts.

## Read an article

Pass the page's address, so relative links and images resolve:

```python
article = parse(html, base_url="https://example.org/article")
print(article.metadata.title, article.pages[0].markdown)
```

```ts
const html = await (await fetch("https://example.org/article")).arrayBuffer();
const article = await parse(html, { baseUrl: "https://example.org/article" });
console.log(article.metadata.title, article.pages[0].markdown);
```

```rust,ignore
let options = ParseOptions {
    base_url: Some("https://example.org/article".into()),
    ..ParseOptions::default()
};
let article = parse(&html, options)?;
```

```sh
curl -s https://example.org/article | parser --base-url https://example.org/article -
```

In Python, `html` is `bytes`. A `str` is read as a path.

If the server names the character set in a header, pass that header too, as `content_type="text/html; charset=windows-1251"`.

## Choose what to keep

By default you get the main content, without menus, headers, footers and ads.

| Option | What it does |
|---|---|
| `only_main_content=False` | Converts the whole page |
| `include_tags=["article"]` | Converts only what these CSS selectors match |
| `exclude_tags=[".newsletter", "aside"]` | Leaves out what these match |
| `images="omit"` | Leaves images out. `"inline"` keeps `data:` images too |
| `formats=["html"]` | Adds the same content as cleaned HTML, in `page.html` |

In TypeScript the names are `onlyMainContent`, `includeTags` and `excludeTags`.

Any selector `querySelectorAll` accepts works, except those that depend on state, such as `:hover`, and `:is()`, `:where()` and `:has()`. `html`, `head` and `body` are not elements here: write `main`, not `body > main`.

## Read what the page says about itself

`metadata` holds the title, description, language, author, dates, canonical address, preview image and keywords. A field is empty if the page does not give it:

```python
about = parse(html, base_url="https://example.org/article").metadata
print(about.title, about.author, about.published, about.canonical_url)
```

```ts
const { metadata } = await parse(html, { baseUrl: "https://example.org/article" });
console.log(metadata.title, metadata.author, metadata.published, metadata.canonicalUrl);
```

`tags` lists every `<meta>` tag, for one the fields leave out. Dates are as the page writes them.

## Read a value the Markdown leaves out

`attributes` reads an attribute from every element a selector matches, in the converted content. Values come back as the page writes them, so a relative address stays relative:

```python
found = parse(html, attributes=[("a.download", "href")]).attributes[0]
print(found.values)
```

```ts
const { attributes } = await parse(html, {
  attributes: [{ selector: "a.download", attribute: "href" }],
});
```

## Follow links, as a crawler does

`document.links` holds the links of the main content. For every link on the page, in Python and Rust:

```python
from stophy_parser import page_links

page_links(html, base_url="https://example.org/article")
```

`page_images` does the same for images. In TypeScript, use `onlyMainContent: false` and read `links`.

In Rust, `OutputFormat::PageReferences` returns both from the same parse as the main content, in `document.page_references`, with each link's text and `rel`.

## Read a feed or a sitemap

RSS, Atom and sitemaps fill `entries`, up to 50,000:

```python
for entry in parse(feed).entries:
    print(entry.updated, entry.title, entry.url)
```

`is_sitemap` is true for an address that is another sitemap, as in a sitemap index.

Next: [Scans and JavaScript pages](scans.md), for a page that comes back empty.
