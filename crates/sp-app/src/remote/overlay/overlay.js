"use strict";
// The overlay pages' one script. It reads what is on screen (the `now` part) as Server-Sent
// Events from the address the page came from, and draws the layers its address names:
//   /overlay/words  /overlay/song  /overlay/next  /overlay/message  /overlay/bug
//   /overlay/timer/NAME  /overlay/value/NAME  /overlay/all?show=words,song,timer:NAME
// Every word it shows is put in with textContent, and every choice in the query is checked
// before it becomes a class or a custom property: nothing typed into an address is ever markup.
(() => {
  const root = document.documentElement;
  const query = new URLSearchParams(location.search);
  const KINDS = ["words", "song", "next", "message", "bug", "timer", "value"];
  const PLACES = ["top-left", "top", "top-right", "left", "center", "right", "bottom-left", "bottom", "bottom-right"];
  const GRACE_MS = 4000; // How long the last picture stays after the stream is lost.
  const RETRY_MS = 6000; // Slower than the server's limit on connecting.

  // ---- What the address asks for -------------------------------------------------------

  const decoded = (word) => {
    try {
      return decodeURIComponent(word);
    } catch {
      return "";
    }
  };
  const path = location.pathname.replace(/^\/overlay\/?/, "").split("/").filter(Boolean).map(decoded);

  /// The layers to draw: one for a page of its own, those `show` names for /overlay/all.
  function layersAsked() {
    if (path[0] === "all") {
      const names = (query.get("show") || "words,song").split(",");
      return names
        .map((name) => {
          const [kind, ...rest] = name.trim().split(":");
          return { kind, arg: rest.join(":") };
        })
        .filter((layer) => KINDS.includes(layer.kind))
        .slice(0, 12);
    }
    return KINDS.includes(path[0]) ? [{ kind: path[0], arg: path[1] || "" }] : [];
  }

  /// A choice from the query: the layer's own (`song.pos=top`) before everyone's (`pos=top`).
  const asked = (kind, key) => query.get(`${kind}.${key}`) ?? query.get(key);
  const number = (text, least, most) => {
    const value = Number(text);
    return text !== null && text !== "" && Number.isFinite(value) ? Math.min(most, Math.max(least, value)) : null;
  };
  const colour = (text) => (text && /^#?(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(text) ? `#${text.replace("#", "")}` : null);
  const yes = (text) => text === "1" || text === "true" || text === "yes";

  // ---- Drawing -------------------------------------------------------------------------

  const el = (tag, name, text) => {
    const made = document.createElement(tag);
    if (name) made.className = name;
    if (text !== undefined && text !== null) made.textContent = text;
    return made;
  };

  /// One layer's cards: a new one fades in where the last fades out, in the same cell.
  class Swap {
    constructor(layer) {
      this.layer = layer;
      this.key = null;
      this.card = null;
    }
    /// Shows what `build` makes, unless `key` is what shows already; `null` shows nothing.
    show(key, build) {
      if (key === this.key) return this.card;
      this.key = key;
      const old = this.card;
      this.card = null;
      if (old) {
        old.classList.remove("in");
        old.classList.add("out");
        const gone = () => old.remove();
        old.addEventListener("transitionend", gone, { once: true });
        setTimeout(gone, fadeOf(this.layer) + 80);
      }
      if (key === null) return null;
      const card = el("div", "card");
      build(card);
      this.layer.append(card);
      // Laid out once before it comes in, so the fade runs.
      void card.offsetWidth;
      card.classList.add("in");
      this.card = card;
      return card;
    }
  }

  const fadeOf = (layer) => Number(layer.dataset.fade || 400);

  /// A layer's element, with the query's choices as its classes and custom properties.
  function layerElement(kind) {
    const layer = el("section", `ov ov-${kind}`);
    const place = asked(kind, "pos");
    if (PLACES.includes(place)) layer.classList.add(`pos-${place}`);
    const style = asked(kind, "style");
    if (["lower", "full", "number", "bar", "text"].includes(style)) layer.classList.add(`style-${style}`);
    const face = asked(kind, "font");
    if (["sans", "inter", "mono"].includes(face) && face !== "sans") layer.classList.add(`font-${face}`);
    const align = asked(kind, "align");
    if (["left", "center", "right"].includes(align)) layer.classList.add(`align-${align}`);
    if (yes(asked(kind, "upper"))) layer.classList.add("upper");
    if (asked(kind, "plate") === "0" || style === "full") layer.classList.add("no-plate");
    const set = (name, value) => value !== null && layer.style.setProperty(name, String(value));
    set("--color", colour(asked(kind, "color")));
    set("--plate", colour(asked(kind, "bg")));
    set("--accent", colour(asked(kind, "accent")));
    const size = number(asked(kind, "size"), 30, 300);
    set("--size", size === null ? null : size / 100);
    set("--safe", number(asked(kind, "margin"), 0, 20));
    const fade = number(asked(kind, "fade"), 0, 5000);
    if (fade !== null) {
      layer.dataset.fade = String(fade);
      layer.style.setProperty("--fade", `${fade}ms`);
    }
    const opacity = number(asked(kind, "opacity"), 5, 100);
    if (opacity !== null) layer.style.setProperty("opacity", String(opacity / 100));
    return layer;
  }

  const plate = (card) => card.appendChild(el("div", "plate"));
  const same = (a, b) => (a || "").trim().toLowerCase() === (b || "").trim().toLowerCase();
  const byName = (map, name) => {
    for (const [key, value] of Object.entries(map || {})) if (same(key, name)) return [key, value];
    return null;
  };
  const language = root.lang || "en";

  // ---- Times ---------------------------------------------------------------------------

  let clockOffset = 0; // The computer's clock less this one's, in ms.
  const serverNow = () => Date.now() + clockOffset;

  function figures(ms, sign) {
    const whole = Math.floor(Math.abs(ms) / 1000);
    const hours = Math.floor(whole / 3600);
    const minutes = Math.floor((whole % 3600) / 60);
    const seconds = String(whole % 60).padStart(2, "0");
    const said = hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${seconds}` : `${minutes}:${seconds}`;
    return (sign || "") + said;
  }

  /// How long until the clock comes round to `target`, or, below zero, how long ago it came (all in
  /// ms): the app's rule, `beside` in crates/sp-app/src/timers.rs. It stands at zero for 12 hours (a
  /// time from 6:00 AM up to 6:00 PM) or 6 hours (any other), then counts to the next time.
  function beside(target, day) {
    const hour = 3600000;
    const since = (day - target + 24 * hour) % (24 * hour);
    const stands = target >= 6 * hour && target < 18 * hour ? 12 * hour : 6 * hour;
    return since < stands ? -since : 24 * hour - since;
  }

  /// What a timer shows now: its figures, whether it is past its end, and how far along it is.
  function timerNow(timer) {
    const kind = (timer.kind && timer.kind.type) || (timer.total_ms != null ? "countdown" : "elapsed");
    const running = timer.started_at != null;
    const counted = (timer.counted_ms || 0) + (running ? Math.max(0, serverNow() - timer.started_at) : 0);
    if (kind === "countdown_to") {
      let left;
      if (running && timer.local_offset_seconds != null) {
        const to = ((timer.kind.hour || 0) * 3600 + (timer.kind.minute || 0) * 60 + (timer.kind.second || 0)) * 1000;
        const day = (((serverNow() + timer.local_offset_seconds * 1000) % 86400000) + 86400000) % 86400000;
        // One with days of the week counts within its day, never over midnight.
        left = (timer.days || []).length ? to - day : beside(to, day);
        // Rounded up while it counts down, as the countdown below and the app's window.
        if (left > 0) left = Math.ceil(left / 1000) * 1000;
      } else {
        left = (timer.held_seconds || 0) * 1000;
      }
      const over = left < 0;
      return { text: over && timer.overrun ? figures(left, "+") : figures(Math.max(0, left)), over: over && !!timer.overrun, part: null };
    }
    if (kind === "countdown") {
      const total = timer.total_ms || 0;
      const left = total - counted;
      // Rounded up while it counts down, as a clock on the wall is read.
      const shown = left > 0 ? Math.ceil(left / 1000) * 1000 : left;
      const over = left < 0 && !!timer.overrun;
      const part = total > 0 ? Math.min(1, counted / total) : null;
      return { text: over ? figures(shown, "+") : figures(Math.max(0, shown)), over, part };
    }
    const start = ((timer.kind && timer.kind.start) || 0) * 1000;
    const end = timer.total_ms;
    let at = start + counted;
    const over = end != null && at > end;
    if (over && !timer.overrun) at = end;
    return { text: figures(at), over: over && !!timer.overrun, part: end != null && end > start ? Math.min(1, (at - start) / (end - start)) : null };
  }

  /// A message's words with its tokens filled in: {Clock} and {Timer: NAME}, in any case and with or
  /// without spaces, by the app's own rule (`each_token` in crates/sp-app/src/messages.rs). A timer's
  /// exact name wins over one that differs in capitals or spaces, and a name may have a brace in it.
  /// Nothing stands for a timer that isn't there. Anything else in braces stays as typed.
  ///
  /// The words are read once, and what comes back says them as they are now, each time it is asked
  /// (four times a second): it works out each value once, and joins them anew only when one changed.
  function filled(text, now, clock = clockText, says = (timer) => timerNow(timer).text) {
    const timers = timersOf(now);
    const names = timers.map((timer) => plainName(timer.name));
    const clockAt = /\{\s*clock\s*\}/iy;
    const timerAt = /\{\s*timer\s*:/iy;
    const brace = /[{}]/g;
    const pieces = []; // Words as typed, or the place of a value.
    const values = [];
    const places = new Map();
    const value = (of, say) => {
      if (!places.has(of)) places.set(of, values.push(say) - 1);
      pieces.push(places.get(of));
    };
    let at = 0;
    for (;;) {
      const open = text.indexOf("{", at);
      if (open < 0) break;
      pieces.push(text.slice(at, open));
      clockAt.lastIndex = timerAt.lastIndex = open;
      if (clockAt.test(text)) {
        value("clock", clock);
        at = clockAt.lastIndex;
        continue;
      }
      if (timerAt.test(text)) {
        const from = timerAt.lastIndex;
        let end = -1;
        let exact = false;
        let found = null;
        // The longest name that fits, then the exact one, then the first.
        names.forEach((plain, i) => {
          const to = nameEnd(text, from, plain);
          if (to < 0 || to < end) return;
          const alike = timers[i].name.trim() === text.slice(from, to).trim();
          if (to > end || (alike && !exact)) [end, exact, found] = [to, alike, timers[i]];
        });
        if (found) {
          const timer = found;
          value(timer, () => says(timer));
          at = end + 1;
          continue;
        }
        // One never closed is typed words still.
        brace.lastIndex = from;
        const next = brace.exec(text);
        if (next && next[0] === "}") {
          at = next.index + 1;
          continue;
        }
      }
      pieces.push("{");
      at = open + 1;
    }
    pieces.push(text.slice(at));
    let was = null;
    let said = "";
    return () => {
      const are = values.map((say) => say());
      if (!was || are.some((word, i) => word !== was[i])) {
        said = pieces.map((piece) => (typeof piece === "number" ? are[piece] : piece)).join("");
        was = are;
      }
      return said;
    };
  }
  const clockText = () => new Date(serverNow()).toLocaleTimeString(language, { hour: "numeric", minute: "2-digit" });

  /// The longest name of a timer looked for in a message, in characters: no real one comes near it,
  /// and without a bound words made to be slow would be (`LONGEST_NAME` in messages.rs).
  const LONGEST_NAME = 1000;
  const plainLetter = (c) => (c === "ς" ? "σ" : c.toLowerCase());
  const plainName = (name) => [...name.trim().replace(/\s+/g, " ")].map(plainLetter).join("");
  /// Where the brace stands that ends a token, when the words from `from` are the timer called
  /// `plain`; -1 if they aren't. It stops at the first letter that differs.
  function nameEnd(text, from, plain) {
    let at = from;
    let n = 0;
    let begun = false;
    let space = false;
    for (let left = LONGEST_NAME; left && at < text.length; left--) {
      const c = String.fromCodePoint(text.codePointAt(at));
      if (/\s/.test(c)) {
        space = begun;
        at += c.length;
        continue;
      }
      if (c === "}" && n === plain.length) return at;
      if (space && plain[n++] !== " ") return -1;
      begun = true;
      space = false;
      const letter = plainLetter(c);
      if (!plain.startsWith(letter, n)) return -1;
      n += letter.length;
      at += c.length;
    }
    return -1;
  }

  /// The timers in the order of the app's list; `now` has them by id.
  const timersOf = (now) =>
    Object.values(now.timers || {})
      .filter((timer) => typeof timer.name === "string")
      .sort((a, b) => (a.number || 0) - (b.number || 0));
  /// The timer an address names: the one called exactly so, or else the first called so but for
  /// capitals and spaces; the first in the list for an address with no name.
  function timerCalled(now, name) {
    const timers = timersOf(now);
    if (!name) return timers[0];
    const exact = timers.find((timer) => timer.name.trim() === name.trim());
    return exact || timers.find((timer) => plainName(timer.name) === plainName(name));
  }

  // ---- The layers ----------------------------------------------------------------------

  /// Each kind of layer: `draw(now)` when the state changes, `tick(now)` four times a second
  /// for what runs by the clock.
  const MAKERS = {
    words(layer, swap) {
      return {
        draw(now) {
          const lines = Array.isArray(now.lines) && now.lines.length ? now.lines.join("\n") : now.words;
          const text = now.audience_on === false || now.words_hidden ? "" : (lines || "").trim();
          swap.show(text || null, (card) => plate(card).append(el("div", "text", text)));
        },
      };
    },
    song(layer, swap) {
      const hold = number(asked("song", "hold"), 0, 3600);
      let showing = null;
      let since = 0;
      return {
        draw(now) {
          const title = now.audience_on === false ? "" : (now.song || "").trim();
          if (title !== showing) {
            showing = title;
            since = Date.now();
          }
          this.tick(now);
        },
        tick(now) {
          const title = showing || "";
          const held = hold && Date.now() - since > hold * 1000;
          const credits = (now.song_credits || "").trim();
          swap.show(title && !held ? `${title}\n${credits}` : null, (card) => {
            const on = plate(card);
            on.append(el("div", "title", title));
            if (credits && asked("song", "credits") !== "0") on.append(el("div", "credits", credits));
          });
        },
      };
    },
    next(layer, swap) {
      const label = asked("next", "label") ?? document.body.dataset.next ?? "Next";
      return {
        draw(now) {
          let title = "";
          let words = "";
          if (now.next_kind === "slide") {
            title = now.next_group || "";
            words = (now.next_words || "").replace(/ \/ /g, "\n");
          } else if (now.next_kind === "item") {
            words = now.next_song || "";
          }
          swap.show(words || title ? `${title}\n${words}` : null, (card) => {
            const on = plate(card);
            const head = on.appendChild(el("div", "head"));
            if (label) head.append(el("div", "label", label));
            if (title) head.append(el("div", "group", title));
            if (words) on.append(el("div", "text", words));
          });
        },
      };
    },
    message(layer, swap) {
      let raw = "";
      let words = () => "";
      return {
        draw(now) {
          raw = String(now.message_text ?? now.message ?? "");
          words = now.audience_on === false ? () => "" : filled(raw, now);
          this.tick();
        },
        tick() {
          const text = words().trim();
          // A token's figures change in place: the card stays, its words are set again.
          const card = swap.show(text ? raw : null, (made) => plate(made).append(el("div", "text", text)));
          const shown = card && card.querySelector(".text");
          if (shown && shown.textContent !== text) shown.textContent = text;
        },
      };
    },
    bug(layer, swap) {
      const word = (asked("bug", "text") || "").slice(0, 40);
      let picture = null; // null: not known yet; true or false once it is.
      const look = new Image();
      look.onload = () => {
        picture = true;
        if (last) draw(last);
      };
      look.onerror = () => {
        picture = false;
        if (last) draw(last);
      };
      if (!word) look.src = "/overlay/logo";
      else picture = false;
      let last = null;
      const draw = (now) => {
        last = now;
        if (picture) {
          swap.show("picture", (card) => {
            const shown = el("img");
            shown.alt = "";
            shown.src = "/overlay/logo";
            card.append(shown);
          });
        } else if (picture === false && word) {
          swap.show(word, (card) => card.append(el("div", "word", word)));
        } else {
          swap.show(null);
        }
      };
      return { draw };
    },
    timer(layer, swap, arg) {
      const named = asked("timer", "label");
      return {
        draw(now) {
          this.tick(now);
        },
        tick(now) {
          const timer = timerCalled(now, arg);
          if (!timer) return swap.show(null);
          const said = named === "0" ? "" : named ? named.slice(0, 60) : timer.name;
          const card = swap.show(`${timer.name}\n${said}`, (made) => {
            const on = plate(made);
            if (said) on.append(el("div", "label", said));
            on.append(el("div", "figures"));
            on.appendChild(el("div", "track")).append(el("div", "fill"));
          });
          const at = timerNow(timer);
          const shown = card.querySelector(".figures");
          if (shown.textContent !== at.text) shown.textContent = at.text;
          card.classList.toggle("over", at.over);
          const track = card.querySelector(".track");
          track.hidden = at.part === null || asked("timer", "bar") === "0";
          if (at.part !== null) card.querySelector(".fill").style.setProperty("transform", `scaleX(${at.part.toFixed(4)})`);
        },
      };
    },
    value(layer, swap, arg) {
      const goal = number(asked("value", "goal"), 0, 1e15);
      const named = asked("value", "label");
      const chosen = ["number", "bar", "text"].find((style) => layer.classList.contains(`style-${style}`));
      const written = new Intl.NumberFormat(language, { maximumFractionDigits: 2 });
      return {
        draw(now) {
          const found = arg ? byName(now.values, arg) : Object.entries(now.values || {})[0];
          const text = found && found[1] != null ? String(found[1]).trim() : "";
          if (!found || !text) return swap.show(null);
          // The number itself where the value is one; else the one number in its words
          // ("$32,480"), so a total typed as words still fills its bar.
          let amount = (byName(now.value_numbers, found[0]) || [])[1];
          if (typeof amount !== "number" && goal) {
            const figures = text.replace(/[,\s\u00a0]/g, "").match(/-?\d+(?:\.\d+)?/g);
            if (figures && figures.length === 1) amount = Number(figures[0]);
          }
          const style = chosen || (goal && typeof amount === "number" ? "bar" : typeof amount === "number" ? "number" : "text");
          layer.classList.toggle("style-bar", style === "bar");
          const label = named === "0" ? "" : named ? named.slice(0, 60) : found[0];
          const bar = style === "bar" && goal && typeof amount === "number";
          // The card stays while only the figures change, so a total counts up in place.
          const card = swap.show(`${found[0]}\n${style}\n${label}\n${style === "text" ? text : ""}`, (made) => {
            const on = plate(made);
            if (label) on.append(el("div", "label", label));
            if (style === "text") {
              on.append(el("div", "words", text));
            } else if (bar) {
              const row = on.appendChild(el("div", "row"));
              row.append(el("div", "number"), el("div", "goal"));
              on.appendChild(el("div", "bar")).append(el("div", "fill"));
            } else {
              on.append(el("div", "number"));
            }
          });
          const shown = card.querySelector(".number");
          if (shown && shown.textContent !== text) shown.textContent = text;
          if (bar) {
            const part = Math.min(1, Math.max(0, amount / goal));
            const of = `${Math.round(part * 100)}% · ${written.format(goal)}`;
            const said = card.querySelector(".goal");
            if (said.textContent !== of) said.textContent = of;
            card.querySelector(".bar .fill").style.setProperty("transform", `scaleX(${part.toFixed(4)})`);
          }
        },
      };
    },
  };

  // ---- Setting up ----------------------------------------------------------------------

  if (yes(query.get("backdrop"))) root.classList.add("backdrop");
  const stage = document.getElementById("stage");
  const layers = layersAsked().map(({ kind, arg }) => {
    const element = layerElement(kind);
    element.classList.add("away");
    stage.append(element);
    return { element, ...MAKERS[kind](element, new Swap(element), arg) };
  });
  if (!layers.length) {
    // The page's checks (remote-page/checks.py) load this script with no layer, to try its rules.
    window.overlayRules = { filled, timerCalled };
    return;
  }

  let state = null; // The `now` part as last heard.
  let lostAt = 0;

  // The faces are fetched first, and the first words wait for them (a moment at most), so a
  // plate never comes in empty and its words never change face.
  let facesIn = false;
  const facesDone = () => {
    if (facesIn) return;
    facesIn = true;
    draw();
  };
  setTimeout(facesDone, 1500);
  if (document.fonts && typeof document.fonts.load === "function") {
    const faces = ["400 1em 'SoftPresenter Sans'", "700 1em 'SoftPresenter Sans'", "600 1em 'SP UI'", "600 1em 'SP Mono'"];
    Promise.all(faces.map((face) => document.fonts.load(face).catch(() => null))).then(facesDone);
  } else {
    facesDone();
  }

  function draw() {
    if (!state || !facesIn) return;
    for (const layer of layers) {
      layer.element.classList.remove("away");
      layer.draw(state);
    }
  }
  function heard(now, at) {
    if (typeof at === "number") clockOffset = at - Date.now();
    state = now;
    lostAt = 0;
    draw();
  }
  /// The stream is gone: what shows stays a moment (a blip passes unseen), then all of it goes.
  function lost() {
    if (!lostAt) lostAt = Date.now();
  }
  setInterval(() => {
    if (lostAt && Date.now() - lostAt > GRACE_MS) {
      for (const layer of layers) layer.element.classList.add("away");
      return;
    }
    if (state && facesIn) for (const layer of layers) if (layer.tick) layer.tick(state);
  }, 250);

  // ---- Sample content, for lining a page up (?sample=1) ----------------------------------

  if (yes(query.get("sample"))) {
    const at = Date.now();
    heard({
      song: "Amazing Grace",
      song_credits: "John Newton · 1779 · Public domain",
      slide: 2,
      slides: 6,
      group: "Verse 2",
      words: "Through many dangers, toils and snares\nI have already come",
      lines: ["Through many dangers, toils and snares\nI have already come"],
      words_hidden: false,
      next_kind: "slide",
      next_song: "Amazing Grace",
      next_slide: 3,
      next_group: "Verse 3",
      next_words: "The Lord has promised good to me / His word my hope secures",
      message: "Welcome",
      message_text: "Tonight's prayer line is open · {Clock}",
      audience_on: true,
      timers: {
        sample: { name: path[1] || "Sermon", kind: { type: "countdown", seconds: 1800 }, started_at: at - 472000, counted_ms: 0, total_ms: 1800000 },
      },
      values: { [path[1] || "Building fund"]: path[0] === "value" && query.get("style") === "text" ? "Pray for the Okafor family as they travel home this week" : "$32,480" },
      value_numbers: path[0] === "value" && query.get("style") === "text" ? {} : { [path[1] || "Building fund"]: 32480 },
    }, at);
    return;
  }

  // ---- The stream ----------------------------------------------------------------------

  // Over HTTPS the pages read the programs' stream with the browser's cookie; the listener on
  // this computer has a stream of its own, of the `now` part alone.
  const STREAM = location.protocol === "https:" ? "/api/v1/events?parts=now" : "/overlay/events";

  /// Reads the stream and hands each `now` to `take(now, at)`; says `gone()` when it is lost.
  /// A stream the server ends or refuses is opened again on a timer of our own.
  function read(take, gone) {
    let source = null;
    let again = 0;
    const open = () => {
      again = 0;
      source = new EventSource(STREAM);
      const message = (event) => {
        let said;
        try {
          said = JSON.parse(event.data);
        } catch {
          return;
        }
        if (said && said.parts && said.parts.now) take(said.parts.now, said.now);
      };
      source.addEventListener("snapshot", message);
      source.addEventListener("change", message);
      const retry = () => {
        gone();
        if (source) source.close();
        source = null;
        if (!again) again = setTimeout(open, RETRY_MS);
      };
      source.addEventListener("closed", retry);
      source.onerror = () => {
        gone();
        // The browser tries again by itself unless the server refused: then it has stopped.
        if (source && source.readyState === EventSource.CLOSED) retry();
      };
    };
    open();
  }

  // Several sources in one program share one browser: one page reads the stream and tells the
  // others, so a scene of many overlays holds one connection, not one each. The page that
  // holds the lock reads; when it closes, the next takes over.
  const shared = "BroadcastChannel" in window && navigator.locks && typeof navigator.locks.request === "function";
  if (!shared || yes(query.get("own"))) {
    read(heard, lost);
    return;
  }
  const channel = new BroadcastChannel("sp-overlay");
  let leading = false;
  let last = null;
  channel.onmessage = (event) => {
    const said = event.data || {};
    if (said.type === "now") {
      heard(said.now, said.at);
    } else if (said.type === "lost") {
      lost();
    } else if (said.type === "hello" && leading && last) {
      channel.postMessage({ type: "now", now: last.now, at: last.at + (Date.now() - last.heard) });
    }
  };
  navigator.locks.request("sp-overlay-stream", () => {
    leading = true;
    read(
      (now, at) => {
        last = { now, at: typeof at === "number" ? at : Date.now() + clockOffset, heard: Date.now() };
        channel.postMessage({ type: "now", now, at });
        heard(now, at);
      },
      () => {
        channel.postMessage({ type: "lost" });
        lost();
      },
    );
    // Held for as long as the page lives.
    return new Promise(() => {});
  });
  channel.postMessage({ type: "hello" });
  // A page that follows asks again if it has heard nothing for a while (the reader was just
  // starting, or has just changed).
  setInterval(() => {
    if (!leading && !state) channel.postMessage({ type: "hello" });
  }, 2000);
})();
