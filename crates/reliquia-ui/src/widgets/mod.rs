//! Catálogo de widgets de `reliquia-ui` (ver la hoja «Componentes» en FigCraft).

mod basic;
mod button;
mod input;
mod list;
mod scroll;
mod slider;
mod tabs;
mod toggle;

pub use basic::{Divider, Frame, IconView, Label, Sides, Tag, TagKind, TextAlign, TooltipBubble};
pub use button::{Button, ButtonKind};
pub use input::{InputKind, TextInput};
pub use list::{FnModel, ListModel, ListRow, VirtualList};
pub use scroll::ScrollView;
pub use slider::{Progress, Slider};
pub use tabs::{Segmented, Tabs};
pub use toggle::{Checkbox, Radio, Switch};
