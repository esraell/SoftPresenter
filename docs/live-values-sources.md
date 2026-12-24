# Live values: sources

A **source** is somewhere live values come from: a fundraiser's total, the testimonial on
screen, the prayer need being prayed for, a score. Studios and churches run SoftPresenter on a
computer or a Raspberry Pi behind a router, where a server on the internet can't reach it. So
SoftPresenter goes out to the server: it fetches a document on a timer, or holds a stream open
and takes what comes.

Each source runs on its own thread, never the screens' or the window's. What it picks out of
what it receives sets live values, which slides, props and stage layouts show.

## Kinds

| Kind | What it does |
|---|---|
| `fetch` | An HTTP GET every `--every` seconds (1 to 86,400; 5 if not given). |
| `sse` | A [Server-Sent Events](https://html.spec.whatwg.org/multipage/server-sent-events.html) stream, held open. |
| `websocket` | A WebSocket, held open. |
| `file` | A file on this computer, looked at twice a second and read again when it changes. |

**fetch.** The answer's `ETag` and `Last-Modified` are sent back with the next request
(`If-None-Match`, `If-Modified-Since`). A server that answers `304 Not Modified` costs almost
nothing, and nothing is set. A document that is the same as the last one sets nothing either.

**sse.** After a drop, the stream is opened again with the last event's id in
`Last-Event-ID`, so the server can send what was missed. The wait before trying again is the
backoff below or the server's `retry:`, whichever is longer (at most 60 s). Each event's data is
a document in the source's format, and its name (`event:`) is kept: rules can take only one
event's data (`--on NAME`), and without rules a named event's document goes to
`<into>.<name>`. Nothing heard for 45 s, not even a comment, opens the stream again: a server
should send a comment line (`: keep-alive`) every 15 to 30 s.

**websocket.** The `--subscribe` message is sent each time it connects. Every text or binary
message is a document in the source's format. A quiet connection is pinged every 20 s, and one
that says nothing for 45 s is opened again.

A value with `stale=` stays fresh while its stream is open, even when nothing new comes. After a
drop it does so again once anything is heard on the new connection (an event, a comment, a
message, a ping's answer): a server that only takes connections and closes them keeps nothing
fresh. A server that sends nothing for 45 s, neither comments nor values, goes stale: its
stream is opened again, and each value's `stale=` time runs until something is heard.

**file.** For programs that write their data into a file: scoreboards, streaming tools. A file
that can't be read, half-written say, is tried again at the next look. It must be a plain file:
a folder, a device or a pipe is refused, and so is a link put in the file's place, unless the
path was a link when the source was added or its path last changed (then that link is
followed).

**Trouble.** A source that fails keeps its last values on screen: it sends nothing until it
works again. It tries again after 1 s, then 2, 4, 8 and so on, up to 60 s. A stream that
brought something starts its waits afresh. The source's state says what it is doing
(`connecting`, `live`, `backoff` with the seconds left, `paused`), when its values last
changed, when it was last heard from, and why it isn't live, as one of a short list of
reasons.

## Formats

`--format` is `json` (the usual), `csv`, `xml`, `rss` (RSS or Atom) or `text`.

- **JSON** is read as it is. Numbers stay numbers.
- **CSV.** The first row names the columns, and each row after it is a record, so a sheet is
  a list of records: `0.raised` is the first row's `raised`. Commas, semicolons or tabs, as
  the first row uses. A cell that is plainly a number (`1520`, `-3.5`) becomes a number; `01234`
  and `1,520` stay text. A spreadsheet published as CSV lets volunteers type the figures.
- **XML.** Each element is a record of its attributes (`@name`), its child elements by name
  (a name used more than once is a list, in order) and its text (`#text`). An element with only
  text is its text. The document is a record holding its root element:
  `scores.team.0.@name`.
- **RSS and Atom.** The feed's items, as a list of records with `title`, `description` (markup
  taken out), `link`, `picture` (an image enclosure, media content or thumbnail), `id` and
  `published`, where the item has them.
- **Text.** The whole text, trimmed; a number if it is one. A number as the path picks a line
  (`0` is the first).

## Mapping

Without `--map`, the whole document is one value, named by `--into` (the source's name if not
given). An object becomes a record and an array a list, so a server can send everything for a
lower third at once and the screens change together.

With `--map FROM=TO`, each rule sets one value:

- `FROM` is where in the document: a dotted path (`data.total`, `items.0.title`), a JSON
  pointer (`/data/total`), or empty for the whole document;
- `TO` is the value it sets (`fundraiser.raised`): letters, digits, `-` and `_`, with dots
  between parts.

A field that isn't there sets nothing, and its value keeps what it had; `source test` lists it as
not found, and for a fetched document or a file `status` says how many weren't there
(`fields_missing`), while the rest goes on. Only the
source's own settings name the values it sets, never the document, so a server can't write
over values another source or the operator set.

## Commands

```text
source list
source add NAME KIND ADDRESS [options]      source add --json '{…}'
source edit NAME [options]                  source edit NAME --json '{…}'
source remove NAME
source pause NAME
source resume NAME
source test NAME | source test NAME KIND ADDRESS [options] | source test --json '{…}'
```

Options: `--format F`, `--every SECONDS`, `--header 'Name: value'`,
`--secret-header 'Name: value'`, `--map FROM=TO`, `--on EVENT` (for the `--map` rules after
it), `--into PATH`, `--subscribe TEXT`, `--paused`. `edit` also takes `--url`, `--kind`,
`--no-headers`, `--no-map` and `--no-subscribe`; a list of headers or rules given to `edit`
replaces the old list.

**`source test`** fetches once, or waits up to 10 s for the first event or message, and says
what each rule would set, changing nothing. Use it while setting a source up. Its reply waits
on a thread of its own; the window and the screens go on meanwhile.

Everything but `source list` (and `sources`) is done at the computer only: a remote page, a
Stream Deck and an AI assistant can see how the sources are doing, never add, change, pause or
test one, and their list has each source's name, kind and state, never its address or file.
`status --json` has `sources`, with each one's state and no address or file.

What a source sends is set all at once, or not at all: a part that names a value not made with
`value add`, or a part of the wrong kind, changes nothing, and the source's `set_error` in
`status` says why. Those values are tried again each time a value is made or changed, so a
source added before its values starts showing once they are made. [`docs/examples/fundraiser`](examples/fundraiser) is a whole example, fed by
a file.

A paused source keeps its values and fetches nothing until resumed.

A source runs only at a computer where it was added or resumed. With a library synced or copied to
a second computer, it is paused there until `source resume NAME`, and a notice says so the first
time. Which ones run is kept for each computer in a file of its own beside `sources.json`
(`sources-on-….json`).

## Limits and safety

- A fetched document or a file is at most **1 MB** (after decompressing); an SSE event, a line
  of a stream or a WebSocket message at most **256 KB**. Anything bigger is refused, and the
  source's state says so.
- Connecting, and a whole fetch with its redirects, take at most **10 s**.
- Addresses are `http`, `https`, `ws` and `wss` only, written in plain ASCII, with no user name
  or password in them (use a header). TLS is always checked, against the same roots the app's
  downloads use. No cookies are kept.
- An address outside never reaches this computer or its own network. A source given an
  address written as local (`localhost`, a name without a dot or ending in `.local`, a private
  or link-local address) reaches it as written. Every other connection, the first and each
  redirect's, for a fetch, an SSE stream or a WebSocket, is refused if the name, or any address
  it resolves to, is local, and goes to the addresses that were checked. So a public name whose
  DNS points at a local address is refused too ("Its address leads to this computer or its
  network"), and so is a name only a local DNS server gives a local address: give such a source
  the address itself. Sources use no proxy.
- A fetch follows at most 3 redirects: only to `http` or `https`, never from `https` to `http`,
  and never from an address outside to one that is local, as written or as it resolves. The
  source's own headers go only to the address it was given (the same scheme, host and port),
  never to where a redirect sends it.
- XML is read without a document type (so no entity is expanded and nothing is fetched), with
  bounds on its nodes, depth, attributes and namespaces.
- At most **32** sources.
- Sources are kept in the data folder as `sources.json`, which only its user may read (mode 600
  on a Mac and on Linux), written whole so a power cut never leaves half of it. One that can't
  be read is kept beside itself and the app starts with none. Each source in it is checked as
  one added is: one that couldn't be added (a header with a line break in it, a file given by
  half its path), a second of one name, or one past 32 is left out, the file is kept beside
  itself as it was, and the sources that run are saved in its place. A copy kept beside it is
  for its user alone, too.
- **Secrets are never shown:** headers named like a key (`Authorization`, `X-Api-Key`, anything
  with `token`, `key`, `secret`, `auth`, `pass`, `signature`, `session` or `cookie` in its name),
  headers added with `--secret-header`, the subscribe message, and anything in an address that
  looks like a key (a query value named like one, or a long run of letters and digits). Lists
  and the status show `***` in their place, and the log names only the source and its trouble.
  Errors never repeat a header's value, what a server sent, or what settings given as JSON
  held.
- A source reads any address its admin gives, this computer's own network included: that is
  how a scoreboard on the church's network is read. So adding, changing and testing sources is
  for the computer and admins only.

## Example: a Cloudflare Worker

A Worker that keeps an event's figures in KV and serves them both ways: a JSON document for
`fetch`, and a stream of prayer needs for `sse`. Not deployed anywhere; a starting point.

```js
// wrangler.toml: a KV namespace bound as EVENT, and a secret SP_TOKEN.
export default {
  async fetch(request, env) {
    if (request.headers.get("Authorization") !== `Bearer ${env.SP_TOKEN}`) {
      return new Response("Unauthorized", { status: 401 });
    }
    const { pathname } = new URL(request.url);

    // fetch: {"raised": 1520, "goal": 5000, "testimonial": {"name": "…", "photo": "https://…", "text": "…"}}
    if (pathname === "/fundraiser.json") {
      const text = (await env.EVENT.get("fundraiser")) ?? "{}";
      const etag = `"${await digest(text)}"`;
      if (request.headers.get("If-None-Match") === etag) {
        return new Response(null, { status: 304, headers: { ETag: etag } });
      }
      return new Response(text, {
        headers: { "Content-Type": "application/json", ETag: etag, "Cache-Control": "no-store" },
      });
    }

    // sse: an event named "need" whenever the current need changes, a comment otherwise.
    if (pathname === "/needs") {
      const { readable, writable } = new TransformStream();
      const writer = writable.getWriter();
      const encoder = new TextEncoder();
      let lastId = request.headers.get("Last-Event-ID") ?? "";
      (async () => {
        for (let i = 0; i < 40; i++) {
          const need = await env.EVENT.get("need", "json"); // {"id": "17", "name": "…", "text": "…"}
          if (need && need.id !== lastId) {
            lastId = need.id;
            await writer.write(encoder.encode(`id: ${need.id}\nevent: need\ndata: ${JSON.stringify(need)}\n\n`));
          } else {
            await writer.write(encoder.encode(": keep-alive\n\n"));
          }
          await new Promise((resolve) => setTimeout(resolve, 15000));
        }
        await writer.close(); // SoftPresenter opens it again, with Last-Event-ID.
      })();
      return new Response(readable, {
        headers: { "Content-Type": "text/event-stream", "Cache-Control": "no-cache" },
      });
    }
    return new Response("Not found", { status: 404 });
  },
};

async function digest(text) {
  const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("").slice(0, 32);
}
```

And the two sources:

```text
source add fundraiser fetch https://event.example.workers.dev/fundraiser.json --every 5 \
  --secret-header "Authorization: Bearer …"

source add needs sse https://event.example.workers.dev/needs \
  --secret-header "Authorization: Bearer …" --on need --map name=prayer.name --map text=prayer.need
```

The first sets the record `fundraiser` (`fundraiser.raised`, `fundraiser.goal`,
`fundraiser.testimonial.name` and so on, for the lower third's text and picture). The second
sets `prayer.name` and `prayer.need` each time the need changes.
