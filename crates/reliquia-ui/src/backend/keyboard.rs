//! Traducción de teclas X11 (keycode + estado) a [`KeyEvent`], sin `libxkbcommon`.
//!
//! Usa el mapa núcleo del servidor (`GetKeyboardMapping`), que con XKB activo expone
//! el grupo 1 en las columnas 0–1 y el nivel AltGr en 4–5. Alcanza para las
//! distribuciones latinas (es, la-latam, us-intl): incluye teclas muertas para
//! «á é í ó ú ü ñ» y AltGr para «@ # ~ \ |».

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GetKeyboardMappingReply, KeyButMask};

use crate::event::{Key, KeyEvent, Modifiers};

const NO_SYMBOL: u32 = 0;

// Teclas muertas (keysymdef.h).
const DEAD_GRAVE: u32 = 0xfe50;
const DEAD_ACUTE: u32 = 0xfe51;
const DEAD_CIRCUMFLEX: u32 = 0xfe52;
const DEAD_TILDE: u32 = 0xfe53;
const DEAD_DIAERESIS: u32 = 0xfe57;

pub struct Keyboard {
    min_keycode: u8,
    per_keycode: usize,
    syms: Vec<u32>,
    dead: Option<u32>,
}

impl Keyboard {
    pub fn new(conn: &impl Connection) -> Result<Self, super::Error> {
        let mut kb = Self { min_keycode: 8, per_keycode: 0, syms: Vec::new(), dead: None };
        kb.refresh(conn)?;
        Ok(kb)
    }

    /// Construye el mapa a partir de una respuesta `GetKeyboardMapping` ya pedida en pipeline.
    pub fn from_reply(min_keycode: u8, reply: GetKeyboardMappingReply) -> Self {
        Self {
            min_keycode,
            per_keycode: usize::from(reply.keysyms_per_keycode),
            syms: reply.keysyms,
            dead: None,
        }
    }

    /// Relee el mapa (tras un `MappingNotify`, p. ej. cambio de distribución).
    pub fn refresh(&mut self, conn: &impl Connection) -> Result<(), super::Error> {
        let setup = conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let reply = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        self.min_keycode = min;
        self.per_keycode = usize::from(reply.keysyms_per_keycode);
        self.syms = reply.keysyms;
        self.dead = None;
        Ok(())
    }

    fn sym(&self, keycode: u8, col: usize) -> u32 {
        if keycode < self.min_keycode || col >= self.per_keycode {
            return NO_SYMBOL;
        }
        let base = usize::from(keycode - self.min_keycode) * self.per_keycode;
        self.syms.get(base + col).copied().unwrap_or(NO_SYMBOL)
    }

    /// Keysym para el estado dado (Mayús, Bloq Mayús y AltGr).
    fn keysym(&self, keycode: u8, state: KeyButMask) -> u32 {
        let shift = state.contains(KeyButMask::SHIFT);
        let caps = state.contains(KeyButMask::LOCK);
        let altgr = state.contains(KeyButMask::MOD5);
        let (lo, hi) = if altgr && self.per_keycode >= 5 { (4, 5) } else { (0, 1) };
        let lower = self.sym(keycode, lo);
        let upper = self.sym(keycode, hi);
        let lower = if lower == NO_SYMBOL && altgr { self.sym(keycode, 0) } else { lower };
        let is_alpha = char::from_u32(lower).is_some_and(|c| c.is_alphabetic()) || (0x1000000..0x1110000).contains(&lower);
        let want_upper = shift ^ (caps && is_alpha);
        if want_upper && upper != NO_SYMBOL {
            upper
        } else if want_upper && is_alpha {
            // Mapa con una sola columna para letras: derivar la mayúscula.
            keysym_char(lower).and_then(|c| c.to_uppercase().next()).map_or(lower, |c| c as u32)
        } else {
            lower
        }
    }

    pub fn translate(&mut self, keycode: u8, state: KeyButMask) -> Option<KeyEvent> {
        let mods = Modifiers {
            shift: state.contains(KeyButMask::SHIFT),
            ctrl: state.contains(KeyButMask::CONTROL),
            alt: state.contains(KeyButMask::MOD1),
            logo: state.contains(KeyButMask::MOD4),
        };
        let sym = self.keysym(keycode, state);
        let key = match sym {
            0xff0d | 0xff8d => Key::Enter,
            0xff1b => Key::Escape,
            0xff09 | 0xfe20 => Key::Tab,
            0xff08 => Key::Backspace,
            0xffff | 0xff9f => Key::Delete,
            0xff51 | 0xff96 => Key::Left,
            0xff52 | 0xff97 => Key::Up,
            0xff53 | 0xff98 => Key::Right,
            0xff54 | 0xff99 => Key::Down,
            0xff50 | 0xff95 => Key::Home,
            0xff57 | 0xff9c => Key::End,
            0xff55 | 0xff9a => Key::PageUp,
            0xff56 | 0xff9b => Key::PageDown,
            0x20 => Key::Space,
            DEAD_GRAVE | DEAD_ACUTE | DEAD_CIRCUMFLEX | DEAD_TILDE | DEAD_DIAERESIS => {
                if mods.ctrl || mods.alt {
                    return None;
                }
                // Dos muertas seguidas escriben el acento solo.
                if let Some(prev) = self.dead.take() {
                    let c = dead_spacing(prev);
                    return Some(KeyEvent { key: Key::Char(c), text: Some(c.to_string()), mods });
                }
                self.dead = Some(sym);
                return None;
            }
            _ => match keysym_char(sym) {
                Some(c) => Key::Char(c),
                // Modificadores solos (Mayús, Ctrl…) y teclas sin texto.
                None => return None,
            },
        };
        let mut text = match &key {
            Key::Char(c) if !mods.ctrl && !mods.alt => Some(c.to_string()),
            Key::Space if !mods.ctrl && !mods.alt => Some(" ".to_string()),
            _ => None,
        };
        if let Some(dead) = self.dead.take() {
            if let Some(t) = &text {
                let base = t.chars().next().unwrap_or(' ');
                text = Some(match compose(dead, base) {
                    Some(c) => c.to_string(),
                    None if base == ' ' => dead_spacing(dead).to_string(),
                    None => format!("{}{}", dead_spacing(dead), base),
                });
            }
        }
        let key = match (&key, &text) {
            (Key::Char(_), Some(t)) if t.chars().count() == 1 => Key::Char(t.chars().next().unwrap_or(' ')),
            _ => key,
        };
        Some(KeyEvent { key, text, mods })
    }
}

fn keysym_char(sym: u32) -> Option<char> {
    xkeysym::Keysym::from(sym).key_char().filter(|c| !c.is_control())
}

fn dead_spacing(dead: u32) -> char {
    match dead {
        DEAD_GRAVE => '`',
        DEAD_ACUTE => '´',
        DEAD_CIRCUMFLEX => '^',
        DEAD_TILDE => '~',
        _ => '¨',
    }
}

/// Composición de tecla muerta + letra (las del español, portugués y francés).
fn compose(dead: u32, c: char) -> Option<char> {
    let table: &[(char, char)] = match dead {
        DEAD_ACUTE => &[
            ('a', 'á'), ('e', 'é'), ('i', 'í'), ('o', 'ó'), ('u', 'ú'), ('y', 'ý'), ('c', 'ć'), ('n', 'ń'),
            ('A', 'Á'), ('E', 'É'), ('I', 'Í'), ('O', 'Ó'), ('U', 'Ú'), ('Y', 'Ý'), ('C', 'Ć'), ('N', 'Ń'),
        ],
        DEAD_GRAVE => &[
            ('a', 'à'), ('e', 'è'), ('i', 'ì'), ('o', 'ò'), ('u', 'ù'),
            ('A', 'À'), ('E', 'È'), ('I', 'Ì'), ('O', 'Ò'), ('U', 'Ù'),
        ],
        DEAD_CIRCUMFLEX => &[
            ('a', 'â'), ('e', 'ê'), ('i', 'î'), ('o', 'ô'), ('u', 'û'),
            ('A', 'Â'), ('E', 'Ê'), ('I', 'Î'), ('O', 'Ô'), ('U', 'Û'),
        ],
        DEAD_TILDE => &[('a', 'ã'), ('o', 'õ'), ('n', 'ñ'), ('A', 'Ã'), ('O', 'Õ'), ('N', 'Ñ')],
        DEAD_DIAERESIS => &[
            ('a', 'ä'), ('e', 'ë'), ('i', 'ï'), ('o', 'ö'), ('u', 'ü'), ('y', 'ÿ'),
            ('A', 'Ä'), ('E', 'Ë'), ('I', 'Ï'), ('O', 'Ö'), ('U', 'Ü'),
        ],
        _ => &[],
    };
    table.iter().find(|(b, _)| *b == c).map(|(_, r)| *r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kb_with(rows: &[[u32; 6]]) -> Keyboard {
        Keyboard { min_keycode: 8, per_keycode: 6, syms: rows.iter().flatten().copied().collect(), dead: None }
    }

    // keycode 8: a/A, 9: dead_acute/dead_diaeresis, 10: 2/"/·/@ (AltGr), 11: n
    fn spanish() -> Keyboard {
        kb_with(&[
            [0x61, 0x41, 0, 0, 0xe6, 0xc6],
            [DEAD_ACUTE, DEAD_DIAERESIS, 0, 0, 0x7b, 0],
            [0x32, 0x22, 0, 0, 0x40, 0],
            [0x6e, 0x4e, 0, 0, 0, 0],
        ])
    }

    #[test]
    fn plain_and_shifted_letters() {
        let mut kb = spanish();
        assert_eq!(kb.translate(8, KeyButMask::default()).unwrap().text.as_deref(), Some("a"));
        assert_eq!(kb.translate(8, KeyButMask::SHIFT).unwrap().text.as_deref(), Some("A"));
        assert_eq!(kb.translate(8, KeyButMask::LOCK).unwrap().text.as_deref(), Some("A"));
    }

    #[test]
    fn altgr_gives_at_sign() {
        let mut kb = spanish();
        assert_eq!(kb.translate(10, KeyButMask::MOD5).unwrap().text.as_deref(), Some("@"));
    }

    #[test]
    fn dead_keys_compose_spanish_accents() {
        let mut kb = spanish();
        assert!(kb.translate(9, KeyButMask::default()).is_none());
        let e = kb.translate(8, KeyButMask::default()).unwrap();
        assert_eq!(e.text.as_deref(), Some("á"));
        assert_eq!(e.key, Key::Char('á'));
        assert!(kb.translate(9, KeyButMask::SHIFT).is_none());
        assert_eq!(kb.translate(8, KeyButMask::SHIFT).unwrap().text.as_deref(), Some("Ä"));
        assert!(kb.translate(9, KeyButMask::default()).is_none());
        assert_eq!(kb.translate(11, KeyButMask::default()).unwrap().text.as_deref(), Some("ń"));
    }

    #[test]
    fn ctrl_letters_have_no_text() {
        let mut kb = spanish();
        let e = kb.translate(8, KeyButMask::CONTROL).unwrap();
        assert_eq!(e.key, Key::Char('a'));
        assert!(e.text.is_none());
        assert!(e.mods.ctrl);
    }
}
