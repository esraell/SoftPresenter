//! Refusals to open slide web boxes, shared by their inspector and Notices.

use std::collections::HashMap;

use sp_video::web::{OpenError, Opening, Refusal};

use crate::{i18n::t, notices::Notices};

pub(crate) fn wording(reason: Refusal) -> &'static str {
    match reason {
        Refusal::Unguarded => t(
            "notices.web.unguarded",
            "Web pages from the internet can't be shown: SoftPresenter couldn't start the filter that keeps them away from this computer and its network. Opening SoftPresenter again may fix it.",
        ),
        Refusal::RuntimeUnavailable => t(
            "notices.web.unavailable",
            "Web pages on slides need the Microsoft Edge WebView2 Runtime on this computer.",
        ),
        Refusal::RuntimeUpdate => {
            t("notices.web.update", "Web pages on slides need Microsoft Edge WebView2 Runtime version 131 or newer.")
        }
        Refusal::StartFailed => {
            t("notices.web.start_failed", "Web pages on slides are unavailable because WebView2 couldn't start.")
        }
    }
}

const REASONS: [Refusal; 4] =
    [Refusal::Unguarded, Refusal::RuntimeUnavailable, Refusal::RuntimeUpdate, Refusal::StartFailed];

#[derive(Default)]
pub(crate) struct WebNotices {
    refused: HashMap<String, Refusal>,
    said: [Option<&'static str>; REASONS.len()],
}

impl WebNotices {
    /// Keeps the inspector's per-box reasons in step with the boxes the app wants to open.
    pub(crate) fn sync_boxes(&mut self, errors: &HashMap<String, OpenError>) -> bool {
        let refused: HashMap<_, _> = errors
            .iter()
            .filter_map(|(key, error)| match error {
                OpenError::Refused(reason) => Some((key.clone(), *reason)),
                OpenError::Other(_) => None,
            })
            .collect();
        let changed = self.refused != refused;
        self.refused = refused;
        changed
    }

    /// A refusal stays in Notices until a page opens that could have been refused for that reason.
    pub(crate) fn report_refusal(&mut self, reason: Refusal, notices: &mut Notices) -> bool {
        let at = REASONS.iter().position(|&known| known == reason).expect("a known web refusal");
        let said = &mut self.said[at];
        if said.is_some() {
            return false;
        }
        let text = wording(reason);
        notices.lasting_trouble(text);
        *said = Some(text);
        true
    }

    pub(crate) fn page_opened(&mut self, address: &str, notices: &mut Notices) -> bool {
        let mut changed = false;
        for (reason, said) in REASONS.into_iter().zip(&mut self.said) {
            if let Some(text) = *said
                && (reason != Refusal::Unguarded || Opening::for_opened_address(address) == Opening::Outside)
            {
                notices.withdraw(text);
                *said = None;
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn refusal(&self, url: &str, frame: sp_model::SlideRect) -> Option<Refusal> {
        if self.refused.is_empty() {
            return None;
        }
        let reason = |address: &str| self.refused.get(&sp_render::web_key(address, frame.w, frame.h)).copied();
        reason(url).or_else(|| crate::web_stand_in(url).as_deref().and_then(reason))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::notices::Look;

    #[test]
    fn refused_boxes_share_one_seen_notice_until_an_outside_page_opens() {
        with_language(Language::English, || {
            let mut web = WebNotices::default();
            let mut notices = Notices::default();
            let reason = Refusal::Unguarded;
            let mut failures: HashMap<_, _> =
                (0..5).map(|box_number| (format!("box {box_number}"), OpenError::Refused(reason))).collect();
            assert!(web.report_refusal(reason, &mut notices));
            for _ in 1..failures.len() {
                assert!(!web.report_refusal(reason, &mut notices));
            }
            assert!(web.sync_boxes(&failures));
            assert_eq!(notices.look(), Look::Trouble(1));
            let notice = notices.entries().next().expect("a web refusal");
            assert_eq!(notice.text, reason.english());
            let entry = notice.id;

            notices.mark_seen();
            let assert_notice_still_seen = |notices: &Notices| {
                assert_eq!(notices.look(), Look::Quiet);
                let remaining: Vec<_> = notices.entries().map(|notice| (notice.id, notice.seen)).collect();
                assert_eq!(remaining, [(entry, true)]);
            };
            for box_number in 0..5 {
                failures.remove(&format!("box {box_number}"));
                assert!(web.sync_boxes(&failures));
                assert_notice_still_seen(&notices);
            }
            failures.insert("box 0".to_owned(), OpenError::Refused(reason));
            assert!(!web.report_refusal(reason, &mut notices));
            assert!(web.sync_boxes(&failures));
            assert_notice_still_seen(&notices);

            assert!(web.page_opened("https://example.org/", &mut notices));
            assert!(notices.entries().next().is_none());

            assert!(web.report_refusal(reason, &mut notices));
            assert_eq!(notices.look(), Look::Trouble(1));
        });
    }

    #[test]
    fn a_local_page_opening_clears_only_the_webview2_notices() {
        with_language(Language::English, || {
            let mut web = WebNotices::default();
            let mut notices = Notices::default();
            for reason in REASONS {
                assert!(web.report_refusal(reason, &mut notices));
            }
            assert_eq!(notices.look(), Look::Trouble(4));

            assert!(web.page_opened("http://localhost:8000/", &mut notices));
            let remaining: Vec<_> = notices.entries().map(|notice| notice.text.as_str()).collect();
            assert_eq!(remaining, [Refusal::Unguarded.english()]);
            assert!(!web.page_opened("https://captions.local/", &mut notices));
            assert!(web.page_opened("https://example.org/", &mut notices));
            assert!(notices.entries().next().is_none());
        });
    }

    #[test]
    fn web_refusals_and_limits_match_approved_wording() {
        let approved = [
            (
                Language::English,
                [
                    "Web pages from the internet can't be shown: SoftPresenter couldn't start the filter that keeps them away from this computer and its network. Opening SoftPresenter again may fix it.",
                    "Web pages on slides need the Microsoft Edge WebView2 Runtime on this computer.",
                    "Web pages on slides need Microsoft Edge WebView2 Runtime version 131 or newer.",
                    "Web pages on slides are unavailable because WebView2 couldn't start.",
                    "The page can't open files, print, or use the camera or microphone.",
                ],
            ),
            (
                Language::Spanish,
                [
                    "No se pueden mostrar páginas web de internet: SoftPresenter no pudo iniciar el filtro que las mantiene apartadas de este ordenador y de su red. Puede que se arregle al abrir SoftPresenter de nuevo.",
                    "Las páginas web en las diapositivas necesitan Microsoft Edge WebView2 Runtime en este ordenador.",
                    "Las páginas web en las diapositivas necesitan Microsoft Edge WebView2 Runtime, versión 131 o posterior.",
                    "Las páginas web en las diapositivas no están disponibles porque WebView2 no pudo iniciarse.",
                    "La página no puede abrir archivos, imprimir ni usar la cámara o el micrófono.",
                ],
            ),
            (
                Language::Russian,
                [
                    "Веб-страницы из интернета показать нельзя: SoftPresenter не смог запустить фильтр, который не пускает их к этому компьютеру и его сети. Возможно, поможет открыть SoftPresenter заново.",
                    "Для веб-страниц на слайдах на этом компьютере нужен Microsoft Edge WebView2 Runtime.",
                    "Для веб-страниц на слайдах нужен Microsoft Edge WebView2 Runtime версии 131 или новее.",
                    "Веб-страницы на слайдах недоступны: WebView2 не удалось запустить.",
                    "Страница не может открывать файлы, печатать и использовать камеру или микрофон.",
                ],
            ),
            (
                Language::Ukrainian,
                [
                    "Вебсторінки з інтернету показати не можна: SoftPresenter не зміг запустити фільтр, який не пускає їх до цього комп’ютера та його мережі. Можливо, допоможе відкрити SoftPresenter знову.",
                    "Для вебсторінок на слайдах на цьому комп’ютері потрібен Microsoft Edge WebView2 Runtime.",
                    "Для вебсторінок на слайдах потрібен Microsoft Edge WebView2 Runtime версії 131 або новішої.",
                    "Вебсторінки на слайдах недоступні: WebView2 не вдалося запустити.",
                    "Сторінка не може відкривати файли, друкувати й використовувати камеру чи мікрофон.",
                ],
            ),
            (
                Language::German,
                [
                    "Webseiten aus dem Internet können nicht gezeigt werden: SoftPresenter konnte den Filter nicht starten, der sie von diesem Computer und seinem Netzwerk fernhält. SoftPresenter neu zu öffnen kann helfen.",
                    "Webseiten auf Folien brauchen die Microsoft Edge WebView2 Runtime auf diesem Computer.",
                    "Webseiten auf Folien brauchen die Microsoft Edge WebView2 Runtime in Version 131 oder neuer.",
                    "Webseiten auf Folien sind nicht verfügbar, weil WebView2 nicht starten konnte.",
                    "Die Seite kann keine Dateien öffnen, nicht drucken und weder Kamera noch Mikrofon verwenden.",
                ],
            ),
        ];
        for (language, expected) in approved {
            with_language(language, || {
                let actual = [
                    ("notices.web.unguarded", wording(Refusal::Unguarded)),
                    ("notices.web.unavailable", wording(Refusal::RuntimeUnavailable)),
                    ("notices.web.update", wording(Refusal::RuntimeUpdate)),
                    ("notices.web.start_failed", wording(Refusal::StartFailed)),
                    ("inspector.web.limits", crate::inspector::web_limits_line()),
                ];
                for ((key, actual), expected) in actual.into_iter().zip(expected) {
                    assert_eq!(actual, expected, "{language:?} {key}");
                }
            });
        }
    }

    #[test]
    fn web_refusals_and_limits_have_words_in_every_language() {
        let english_limits = with_language(Language::English, crate::inspector::web_limits_line);
        for language in Language::ALL {
            with_language(language, || {
                for reason in REASONS {
                    let said = wording(reason);
                    assert_eq!(crate::i18n::english_of(said), reason.english(), "{language:?} {reason:?}");
                    assert_eq!(said == reason.english(), language == Language::English, "{language:?} {reason:?}");
                }
                let limits = crate::inspector::web_limits_line();
                assert_eq!(crate::i18n::english_of(limits), english_limits, "{language:?}");
                assert_eq!(limits == english_limits, language == Language::English, "{language:?}");
            });
        }
    }
}
