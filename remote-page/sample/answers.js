'use strict';
// More answers for the stand-in, beside the recorded ones in remote-fixture.js. These were NOT recorded from the app: they
// are written from the code that makes the real ones (`bible_text` in crates/sp-app/src/theme_cli.rs, `build_range` in
// bible.rs, `ctl_slides` in slide_cli.rs), as a new copy of the app answers, with its two Bibles: the Russian Synodal first,
// then the King James Version. The ids and picture addresses are made up. Every word here is in the public domain.
{
  const reply = (title, slides, data) => ({ ok: true, text: [title, ...slides.map(s => `${String(s.slide).padStart(3)}. [${s.group}] ${s.words}`)].join('\n'), data });
  const slidesReply = (title, slides) => reply(title, slides, slides.map(s => ({ check: null, enabled: true, hot_key: null, label: null, on_screen: false, thumb: null, ...s })));

  // John 3:16-18, verse by verse, as assets/bibles/syn.spbible and kjv.spbible have it
  const JOHN = [
    [16, 'Ибо так возлюбил Бог мир, что отдал Сына Своего Единородного, дабы всякий, верующий в Него, не погиб, но имел жизнь вечную.',
      'For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.'],
    [17, 'Ибо не послал Бог Сына Своего в мир, чтобы судить мир, но чтобы мир спасен был чрез Него.', 'For God sent not his Son into the world to condemn the world; but that the world through him might be saved.'],
    [18, 'Верующий в Него не судится, а неверующий уже осужден, потому что не уверовал во имя Единородного Сына Божия.', 'He that believeth on him is not condemned: but he that believeth not is condemned already, because he hath not believed in the name of the only begotten Son of God.']];
  // A slide a verse. Its words: every translation's, then every translation's reference, parted by " / ". Its group is named as
  // the first translation names the verse, whatever language was typed.
  const verses = last => JOHN.filter(v => v[0] <= last).map(([v, ru, en], n) => ({ slide: n + 1, group: `От Иоанна 3:${v}`, words: `${ru} / ${en} / От Иоанна 3:${v} / John 3:${v}` }));
  const passage = (name, last) => reply(name, verses(last), { passage: name, bibles: ['syn', 'kjv'], slides: verses(last), mark: `JOH.3.16-3.${last}/syn:synodal,kjv:english/breaks,verse` });

  // Morning Hills: Psalm 121 of the Scottish Psalter (1650)
  const HILLS = [
    'I to the hills will lift mine eyes, / From whence doth come mine aid. / My safety cometh from the Lord, / Who heav’n and earth hath made.',
    'Thy foot he’ll not let slide, nor will / He slumber that thee keeps: / Behold, he that keeps Israel, / He slumbers not, nor sleeps.',
    'The Lord thee keeps, the Lord thy shade / On thy right hand doth stay: / The moon by night thee shall not smite, / Nor yet the sun by day.',
    'The Lord shall keep thy soul; he shall / Preserve thee from all ill. / Henceforth thy going out and in / God keep for ever will.'];
  const hills = slidesReply('Morning Hills', HILLS.map((words, n) => { const id = `7d1c0a5e-3b42-4f6a-9c10-00000000000${n + 1}`; return { slide: n + 1, group: `Verse ${n + 1}`, words, id, thumb: `/thumb/${id}/usual/00000000000000a${n + 1}.jpg` }; }));

  // A command → its answer; two words alone answer whatever else begins with them
  const answers = window.REMOTE_FIXTURE.answers = {
    'slides item 3': hills,
    'slides c16b96d3-0530-4151-a064-ee97477976af': hills,
    'slides item 4': slidesReply('John 3:16-18', verses(18).map((s, n) => ({ ...s, id: `7d1c0a5e-3b42-4f6a-9c10-00000000001${n + 1}` }))),      // a passage only listed has no pictures
    'bible history': reply('No passage has been on screen yet.', [], []),
    'bible search': { ok: false, text: 'The sample data has no words to search.' },      // the stand-in's own words too
    'bible text': { ok: false, text: 'The sample data has John 3:16 and John 3:16-18 only.' }      // the stand-in's own words, not the app's
  };
  // The passage is named in the language typed (`passage_typed` in home.rs), its slides as the first translation names them
  const NAMED = [['John 3:16', 'jn 3:16'], ['От Иоанна 3:16', 'Иоанна 3:16', 'Ин 3:16'], ['Від Івана 3:16', 'Івана 3:16', 'Ів 3:16'], ['Johannes 3,16'], ['Juan 3:16']];
  for (const [last, to] of [[16, ''], [18, '-18']]) for (const ways of NAMED) for (const typed of ways) answers[`bible text ${typed}${to}`] = passage(ways[0] + to, last);
}
