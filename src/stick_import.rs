//! Device pictures you import from Joystick Diagrams (github.com/Rexeh/joystick-diagrams): SVG files
//! made in draw.io, a device picture with a labelled box for each control. Each box holds a
//! placeholder the project fills in with your bindings ("BUTTON_7", "AXIS_RX", "POV_1_U"); Star-Panel
//! blanks them, draws the file, and puts your bindings and the live lighting in the boxes itself.
//!
//! The files embed the makers' own product pictures, so Star-Panel never ships them: you download
//! a file yourself and it's kept in Star-Panel's settings folder (stick-diagrams/).

use std::path::PathBuf;
use std::sync::OnceLock;

/// One control's box in the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// the game's name for the input: "button7", "rotx", "slider1", "hat1_up"
    pub input: String,
    /// the placeholder's place (picture units)
    pub at: (f32, f32),
    /// the box around it: x, y, width, height (picture units), when there is one
    pub rect: Option<[f32; 4]>,
    /// where the picture prints the box's number (a sheet's number column), when it has one
    pub num: Option<[f32; 4]>,
}

/// A box the file leaves without a number ("UNSET_A1_B", or "UNSETAX_AX_TWIST" for an axis): its
/// input is "unset:a1_b" / "unsetax:ax_twist" until you number it by pressing its control.
pub fn is_unset(input: &str) -> bool {
    input.starts_with("unset:") || input.starts_with("unsetax:")
}

/// An unset box that waits for an axis (moved), not a button or hat (pressed).
pub fn wants_axis(input: &str) -> bool {
    input.starts_with("unsetax:")
}

pub struct Template {
    /// the picture's area (its viewBox): x, y, width, height
    pub view: [f32; 4],
    pub slots: Vec<Slot>,
    /// the file with the placeholders blanked, ready to draw
    blank: String,
    /// made by Star-Panel from the maker's own button map (numbered as the map), not a downloaded one
    pub from_maps: bool,
}

/// Was this file made by Star-Panel from the maker's button map? Its draw.io diagram names Star-Panel
/// as the program that made it.
pub fn made_from_maps(svg: &str) -> bool {
    svg.contains("host=&quot;Star-Panel&quot;") || svg.contains("host=\"Star-Panel\"")
}

/// The game's input name for a Joystick Diagrams placeholder.
pub fn input_of(placeholder: &str) -> Option<String> {
    let p = placeholder.trim().to_uppercase();
    // boxes with no number yet (makers that number by the profile loaded, as VKB does)
    if let Some(k) = p.strip_prefix("UNSETAX_").filter(|k| !k.is_empty()) {
        return Some(format!("unsetax:{}", k.to_lowercase()));
    }
    if let Some(k) = p.strip_prefix("UNSET_").filter(|k| !k.is_empty()) {
        return Some(format!("unset:{}", k.to_lowercase()));
    }
    // some files spell the first hat as a button ("Button_Pov_U") and the slider without a number
    if let Some(dir) = p.strip_prefix("BUTTON_POV_") {
        return input_of(&format!("POV_1_{dir}"));
    }
    if p == "AXIS_SLIDER" {
        return Some("slider1".into());
    }
    // and the slider without its AXIS_ ("SLIDER_1", in the URSA MINOR files)
    if let Some(n) = p.strip_prefix("SLIDER_").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n > 0) {
        return Some(format!("slider{n}"));
    }
    if let Some(n) = p.strip_prefix("BUTTON_") {
        return n.parse::<u32>().ok().filter(|n| *n > 0).map(|n| format!("button{n}"));
    }
    // some files name an axis the other way round: "X_AXIS" for "AXIS_X"
    if let Some(a) = p.strip_suffix("_AXIS").filter(|a| matches!(*a, "X" | "Y" | "Z" | "RX" | "RY" | "RZ")) {
        return input_of(&format!("AXIS_{a}"));
    }
    if let Some(a) = p.strip_prefix("AXIS_") {
        return match a {
            "X" => Some("x".into()),
            "Y" => Some("y".into()),
            "Z" => Some("z".into()),
            "RX" => Some("rotx".into()),
            "RY" => Some("roty".into()),
            "RZ" => Some("rotz".into()),
            s => s.strip_prefix("SLIDER_").and_then(|n| n.parse::<u32>().ok()).map(|n| format!("slider{n}")),
        };
    }
    // POV_1_U / POV_1_UR ... : the hat's four directions (diagonals aren't bound separately)
    if let Some(rest) = p.strip_prefix("POV_") {
        let (n, dir) = rest.split_once('_')?;
        let n: u32 = n.parse().ok()?;
        let d = match dir {
            "U" => "up",
            "D" => "down",
            "L" => "left",
            "R" => "right",
            _ => return None,
        };
        return Some(format!("hat{n}_{d}"));
    }
    None
}

/// A number cell's placeholder ("NUMBER_A1_B"): the box it numbers ("a1_b").
fn number_key(text: &str) -> Option<String> {
    let k = text.strip_prefix("NUMBER_")?;
    (!k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then(|| k.to_lowercase())
}

fn attr(tag: &str, name: &str) -> Option<f32> {
    let k = format!(" {name}=\"");
    let at = tag.find(&k)? + k.len();
    tag[at..].split('"').next()?.trim_end_matches("px").parse().ok()
}

/// Read a Joystick Diagrams file: its area, each placeholder's box, and the file with them blanked.
/// None if it isn't one (no placeholders).
pub fn parse(svg: &str) -> Option<Template> {
    let svg_tag = &svg[svg.find("<svg")?..];
    let svg_tag = &svg_tag[..svg_tag.find('>')?];
    let view = {
        let k = "viewBox=\"";
        match svg_tag.find(k) {
            Some(at) => {
                let v: Vec<f32> = svg_tag[at + k.len()..].split('"').next()?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])?
            }
            None => [0.0, 0.0, attr(svg_tag, "width")?, attr(svg_tag, "height")?],
        }
    };
    // every box (draw.io writes them as <rect x y width height>)
    let mut rects: Vec<[f32; 4]> = Vec::new();
    for part in svg.split("<rect").skip(1) {
        let tag = &part[..part.find('>').unwrap_or(part.len())];
        if let (Some(x), Some(y), Some(w), Some(h)) = (attr(tag, "x"), attr(tag, "y"), attr(tag, "width"), attr(tag, "height")) {
            if w > 4.0 && h > 4.0 && w < view[2] * 0.6 {
                rects.push([x, y, w, h]);
            }
        }
    }
    // every placeholder in a <text> (the plain fallback draw.io writes beside its HTML labels)
    let mut slots = Vec::new();
    for part in svg.split("<text").skip(1) {
        let Some(close) = part.find('>') else { continue };
        let tag = &part[..close];
        let Some(end) = part[close..].find("</text>") else { continue };
        let content = part[close + 1..close + end].trim();
        let Some(input) = input_of(content) else { continue };
        let (Some(x), Some(y)) = (attr(tag, "x"), attr(tag, "y")) else { continue };
        let at = (x, y - 3.0); // the baseline sits a little below the middle of the text
        let rect = rects
            .iter()
            .filter(|r| at.0 >= r[0] && at.0 <= r[0] + r[2] && at.1 >= r[1] - 2.0 && at.1 <= r[1] + r[3] + 2.0)
            .min_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])))
            .copied();
        if !slots.iter().any(|s: &Slot| s.input == input) {
            slots.push(Slot { input, at, rect, num: None });
        }
    }
    // a sheet's number cells ("NUMBER_A1_B"): where the number of the box "UNSET_A1_B" is printed
    for part in svg.split("<text").skip(1) {
        let Some(close) = part.find('>') else { continue };
        let tag = &part[..close];
        let Some(end) = part[close..].find("</text>") else { continue };
        let Some(key) = number_key(part[close + 1..close + end].trim()) else { continue };
        let (Some(x), Some(y)) = (attr(tag, "x"), attr(tag, "y")) else { continue };
        let at = (x, y - 3.0);
        let cell = rects.iter().filter(|r| at.0 >= r[0] && at.0 <= r[0] + r[2] && at.1 >= r[1] - 2.0 && at.1 <= r[1] + r[3] + 2.0).min_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3]))).copied();
        if let Some(s) = slots.iter_mut().find(|s| s.input.split_once(':').is_some_and(|(_, k)| k == key)) {
            s.num = cell.or(Some([at.0 - 8.0, at.1 - 7.0, 16.0, 14.0]));
        }
    }
    if slots.is_empty() {
        return None;
    }
    // blank every placeholder, in the fallback text and in draw.io's HTML labels alike
    let mut blank = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(gt) = rest.find('>') {
        blank.push_str(&rest[..=gt]);
        rest = &rest[gt + 1..];
        let lt = rest.find('<').unwrap_or(rest.len());
        let text = &rest[..lt];
        // placeholders (and the device-name one, TEMPLATE_NAME) are left out
        if input_of(text).is_none() && number_key(text.trim()).is_none() && text.trim() != "TEMPLATE_NAME" {
            blank.push_str(text);
        }
        rest = &rest[lt..];
    }
    blank.push_str(rest);
    Some(Template { view, slots, blank: without_badge(&blank, view), from_maps: made_from_maps(svg) })
}

/// The file without the project's badge: the small picture in one of the page's lower corners
/// (credited in words under the picture instead).
fn without_badge(svg: &str, view: [f32; 4]) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find("<image") {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let end = tail.find("/>").map(|e| e + 2).or_else(|| tail.find("</image>").map(|e| e + 8)).unwrap_or(tail.len());
        let tag = &tail[..end];
        let head = &tag[..tag.find("href").unwrap_or(tag.len())];
        let corner = match (attr(head, "x"), attr(head, "y"), attr(head, "width"), attr(head, "height")) {
            (Some(x), Some(y), Some(w), Some(h)) => {
                // small, low on the page, in either corner
                w < view[2] * 0.3 && h < view[3] * 0.3 && y > view[1] + view[3] * 0.6 && (x > view[0] + view[2] * 0.55 || x + w < view[0] + view[2] * 0.45)
            }
            _ => false,
        };
        if !corner {
            out.push_str(tag);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn fonts() -> &'static resvg::usvg::FontdbResolver {
    static F: OnceLock<resvg::usvg::FontdbResolver> = OnceLock::new();
    F.get_or_init(resvg::usvg::FontdbResolver::system)
}

impl Template {
    /// The picture (placeholders blanked) at that width: (width, height, straight RGBA).
    pub fn render(&self, width: u32) -> Option<(u32, u32, Vec<u8>)> {
        let resolvers = resvg::usvg::Resolvers { font: fonts(), ..Default::default() };
        let tree = resvg::usvg::Tree::from_str(&self.blank, &resvg::usvg::Options::default(), &resolvers).ok()?;
        let size = tree.size();
        let scale = width as f32 / size.width();
        let height = (size.height() * scale).ceil() as u32;
        let mut pix = resvg::tiny_skia::Pixmap::new(width.max(1), height.max(1))?;
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pix.as_mut());
        // tiny-skia keeps premultiplied alpha; egui wants it straight
        let mut rgba = pix.take();
        for px in rgba.chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut px[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Some((width, height, rgba))
    }
}

/// Corrections for one device: a box's input (as the file numbers it) -> what the device really sends.
pub type Fixes = std::collections::BTreeMap<String, String>;

/// What a box stands for on this device: its correction, else the file's own input.
pub fn effective<'a>(fixes: &'a Fixes, input: &'a str) -> &'a str {
    fixes.get(input).map(String::as_str).unwrap_or(input)
}

/// You pressed `pressed` and clicked the box `slot`: that box is now `pressed`. Whichever box showed
/// `pressed` before takes the clicked box's old input (a swap), so no two boxes claim one input.
pub fn correct(fixes: &mut Fixes, slots: &[Slot], slot: &str, pressed: &str) {
    let old = effective(fixes, slot).to_string();
    if old == pressed {
        return;
    }
    if let Some(other) = slots.iter().map(|s| s.input.as_str()).find(|s| *s != slot && effective(fixes, s) == pressed) {
        fixes.insert(other.to_string(), old);
    }
    fixes.insert(slot.to_string(), pressed.to_string());
    fixes.retain(|k, v| k != v);
}

/// The left-hand Constellation ALPHA numbers part of its thumb cluster differently from the
/// right-hand map its Joystick Diagrams file copies (as VIRPIL's forum also reports): found by
/// pressing each control on a real left ALPHA. Hats' directions, triggers, pinky and brake match.
pub fn alpha_left_fixes() -> Fixes {
    [
        // the lower hat: push, up, right, down, left one number lower
        ("button13", "button12"), ("button14", "button13"), ("button15", "button14"), ("button16", "button15"), ("button17", "button16"),
        // the encoder: up, down, click, hard click
        ("button24", "button21"), ("button23", "button20"), ("button21", "button18"), ("button22", "button19"),
        // the side rocker: up, down, press
        ("button19", "button23"), ("button20", "button24"), ("button18", "button22"),
        // the two plain buttons on the thumb plate
        ("button12", "button6"), ("button6", "button17"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect()
}

/// Is this file the left-hand ALPHA's (not the Prime)? By the name it was downloaded as.
pub fn is_alpha_left(file_name: &str) -> bool {
    let n = file_name.to_lowercase();
    n.contains("alpha l") && !n.contains("prime")
}

/// Corrections a file needs, by the name it was downloaded as, where it's been checked against the
/// device: VIRPIL's own button maps, or a real device's presses.
///  - Constellation ALPHA L: the left grip's own numbering (a real left ALPHA's presses).
///  - Stick VFX: the trigger's second stage is button 6 on VIRPIL's map; the file says 2 (button 2
///    is the button beside the 7-10 selector, which has no box in the file).
/// Checked and right as they are: ALPHA R, ALPHA Prime L and R, WarBRD, Control Panel #1. The
/// MT-50CM2 stick's file counts 4 higher than VIRPIL's grip map all through (a base adding four
/// buttons first, it seems), so it's left as it is.
/// A file Star-Panel made from VIRPIL's maps (`from_maps`) is numbered as the map and needs none.
pub fn known_fixes(file_name: &str, from_maps: bool) -> Option<Fixes> {
    if from_maps {
        return None;
    }
    let n = file_name.to_lowercase();
    if is_alpha_left(file_name) {
        return Some(alpha_left_fixes());
    }
    if n.contains("vfx") {
        return Some([("button2".to_string(), "button6".to_string())].into_iter().collect());
    }
    None
}

/// A picture's axis box as this stick has it. The files (like VIRPIL's maps) call the twist "Z",
/// but many bases report it as Rz, and the game binds that: so "z" stands for "rotz" when the stick
/// has no plain Z axis, or (not plugged in) when only Rz is bound.
pub fn axis_alias(input: &str, device_axes: Option<&[String]>, bound: &dyn Fn(&str) -> bool) -> String {
    if input == "z" {
        let twist = match device_axes {
            Some(axes) => !axes.iter().any(|a| a == "z") && axes.iter().any(|a| a == "rotz"),
            None => !bound("z") && bound("rotz"),
        };
        if twist {
            return "rotz".into();
        }
    }
    input.to_string()
}

/// Pictures kept on this PC to pick from: stick-templates/<maker>/*.svg in Star-Panel's settings folder
/// (the optional stick-pictures download puts them there, stick_pack.rs; your own can go there too).
pub fn templates_folder() -> PathBuf {
    crate::dirs::config().join("stick-templates")
}

/// A picture on this PC that may fit a stick, and how well.
#[derive(Clone, Debug)]
pub struct Choice {
    pub path: PathBuf,
    /// the file's name without its maker ("Constellation ALPHA Prime R")
    pub name: String,
    pub maker: String,
    pub score: u32,
}

/// The maker's folder for a USB vendor id.
pub fn maker_of(vid: u16) -> Option<&'static str> {
    Some(match vid {
        0x3344 => "virpil",
        0x231d => "vkb",
        0x044f => "thrustmaster",
        0x046d | 0x06a3 => "logitech", // Logitech, and Saitek's id
        0x4098 => "winwing",
        0x10f5 => "turtlebeach",
        _ => return None,
    })
}

/// Makers whose USB device is a base that takes many grips: its name says the base, not the grip, so
/// a picture is never picked for it on its own.
fn modular(maker: &str) -> bool {
    matches!(maker, "virpil" | "vkb" | "winwing")
}

/// Products whose USB ids are fixed and known: a piece of their file's name.
fn known_product(vid: u16, pid: u16) -> Option<&'static str> {
    Some(match (vid, pid) {
        (0x044f, 0x0402) => "HOTAS Warthog Flight Stick",
        (0x044f, 0x0404) => "HOTAS Warthog Throttle",
        (0x044f, 0xb10a) => "T.16000M Joystick", // both hands: you pick
        (0x044f, 0xb687) => "TWCS Throttle",
        (0x046d, 0xc215) => "Extreme 3D Pro",
        (0x06a3, 0x0762) => "X52 Professional",
        (0x06a3, 0x0c2d) => "Flight Throttle Quadrant",
        (0x06a3, 0x0763) => "Flight Rudder Pedals",
        _ => return None,
    })
}

fn tokens(s: &str) -> Vec<String> {
    const STOP: [&str; 24] = ["virpil", "vpc", "vkb", "vkbsim", "thrustmaster", "logitech", "saitek", "winwing", "winctrl", "turtle", "beach", "the", "base", "grip", "flight", "controller", "control", "system", "joystick", "stick", "edition", "hotas", "pro", "gaming"];
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| t.len() >= 2 && !STOP.contains(&t.as_str()))
        .collect()
}

/// Every picture on this PC, best for this stick first: its maker's (by USB id), then the ones whose
/// name shares words with the stick's. A stick of no known maker gets them all.
pub fn choices(ids: Option<(u16, u16)>, device_name: &str) -> Vec<Choice> {
    choices_in(&templates_folder(), ids, device_name)
}

fn choices_in(folder: &std::path::Path, ids: Option<(u16, u16)>, device_name: &str) -> Vec<Choice> {
    let maker = ids.and_then(|(v, _)| maker_of(v));
    let known = ids.and_then(|(v, p)| known_product(v, p));
    let dev: Vec<String> = tokens(device_name);
    let mut out = Vec::new();
    let Ok(makers) = std::fs::read_dir(folder) else { return out };
    for m in makers.flatten() {
        let m_name = m.file_name().to_string_lossy().to_string();
        if maker.is_some_and(|k| k != m_name) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(m.path()) else { continue };
        for f in files.flatten() {
            let path = f.path();
            if path.extension().is_none_or(|e| e != "svg") {
                continue;
            }
            let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
            let name = ["Virpil ", "VKB ", "Thrustmaster ", "Logitech ", "WINCTRL ", "Turtle Beach "].iter().fold(stem.clone(), |s, p| s.strip_prefix(p).map(String::from).unwrap_or(s));
            let words = tokens(&stem);
            let mut score = dev.iter().filter(|t| words.contains(t)).count() as u32 * 10;
            if known.is_some_and(|k| stem.contains(k)) {
                score += 100;
            }
            out.push(Choice { path, name, maker: m_name.clone(), score });
        }
    }
    // then by kind: a stick's grips before pedals and panels (and a pedal set's pedals first)
    let kind = |n: &str| {
        let l = n.to_lowercase();
        if l.contains("pedal") || l.contains("rudder") { 2 } else if l.contains("panel") || l.contains("mfd") || l.contains("ufc") || l.contains("icp") { 1 } else { 0 }
    };
    let dev_kind = kind(device_name);
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| (kind(&a.name) != dev_kind).cmp(&(kind(&b.name) != dev_kind))).then_with(|| kind(&a.name).cmp(&kind(&b.name))).then_with(|| a.name.cmp(&b.name)));
    out
}

/// The one picture that surely fits, to use without asking: a fixed product (not a base that takes
/// many grips) whose best match beats every other.
pub fn sure(choices: &[Choice]) -> Option<&Choice> {
    let top = choices.first()?;
    let second = choices.get(1).map(|c| c.score).unwrap_or(0);
    (top.score >= 10 && top.score > second && !modular(&top.maker)).then_some(top)
}

/// Where imported files are kept.
pub fn folder() -> PathBuf {
    crate::dirs::config().join("stick-diagrams")
}

/// Keep a copy of a Joystick Diagrams file for a device (its key); the file name it's kept as.
pub fn import(from: &std::path::Path, key: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(from).map_err(|e| format!("Couldn't read {}: {e}", from.display()))?;
    let t = parse(&text).ok_or("That isn't a Joystick Diagrams device file: it has no BUTTON_ / AXIS_ placeholders.")?;
    // one box is enough for a file Star-Panel made (rudder-only pedals have just the one axis)
    if t.slots.len() < 2 && !t.from_maps {
        return Err("That file has almost no controls in it.".into());
    }
    let name = format!("{key}.svg");
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    std::fs::write(folder().join(&name), text).map_err(|e| e.to_string())?;
    Ok(name)
}

pub fn load(name: &str) -> Option<Template> {
    parse(&std::fs::read_to_string(folder().join(name)).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200px" height="100px" viewBox="-0.5 -0.5 200 100">
<rect x="0" y="0" width="200" height="100" fill="#fff"/>
<rect x="10" y="10" width="60" height="20" rx="3" fill="#fff" stroke="#c00"/>
<switch><foreignObject><div>BUTTON_7</div></foreignObject><text x="40" y="24" font-size="8px" text-anchor="middle">BUTTON_7</text></switch>
<rect x="100" y="50" width="60" height="20" fill="#fff" stroke="#c00"/>
<text x="130" y="64" font-size="8px" text-anchor="middle">AXIS_RX</text>
<text x="20" y="90" font-size="8px">POV_1_U</text>
<text x="100" y="8" font-size="8px">TEMPLATE_NAME</text>
<text x="150" y="95" font-size="12px">https://github.com/Rexeh/joystick-diagrams</text>
<image x="5" y="5" width="90" height="90" xlink:href="data:image/png;base64,MAIN"/>
<image x="170" y="75" width="20" height="20" xlink:href="data:image/png;base64,BADGE"/>
<image x="2" y="75" width="20" height="20" xlink:href="data:image/png;base64,LEFTBADGE"/>
</svg>"##;

    #[test]
    fn the_t16000m_throttle_files_spellings() {
        assert_eq!(input_of("Button_Pov_U").as_deref(), Some("hat1_up"));
        assert_eq!(input_of("Button_Pov_UL"), None, "diagonals aren't bound separately");
        assert_eq!(input_of("Axis_Slider").as_deref(), Some("slider1"));
        assert_eq!(input_of("Axis_RZ").as_deref(), Some("rotz"));
        assert_eq!(input_of("SLIDER_1").as_deref(), Some("slider1"), "the URSA MINOR files' slider");
    }

    #[test]
    fn placeholders_name_the_games_inputs() {
        assert_eq!(input_of("BUTTON_7").as_deref(), Some("button7"));
        assert_eq!(input_of("AXIS_RX").as_deref(), Some("rotx"));
        assert_eq!(input_of("AXIS_SLIDER_1").as_deref(), Some("slider1"));
        assert_eq!(input_of("X_AXIS").as_deref(), Some("x"), "the MT-50 CM2 throttle's spelling");
        assert_eq!(input_of("RZ_AXIS").as_deref(), Some("rotz"));
        assert_eq!(input_of("FOO_AXIS"), None);
        assert_eq!(input_of("POV_1_L").as_deref(), Some("hat1_left"));
        assert_eq!(input_of("POV_1_UR"), None, "diagonals aren't bound on their own");
        assert_eq!(input_of("BUTTON_0"), None);
        assert_eq!(input_of("Hello"), None);
    }

    #[test]
    fn a_file_gives_each_control_its_box_and_blanks_the_placeholders() {
        let t = parse(SAMPLE).unwrap();
        assert_eq!(t.view, [-0.5, -0.5, 200.0, 100.0]);
        let b7 = t.slots.iter().find(|s| s.input == "button7").unwrap();
        assert_eq!(b7.rect, Some([10.0, 10.0, 60.0, 20.0]), "the smallest box around it, not the page");
        assert_eq!(t.slots.iter().find(|s| s.input == "rotx").unwrap().rect, Some([100.0, 50.0, 60.0, 20.0]));
        assert!(t.slots.iter().any(|s| s.input == "hat1_up" && s.rect.is_none()));
        assert!(!t.blank.contains("BUTTON_7") && !t.blank.contains("AXIS_RX") && !t.blank.contains(">TEMPLATE_NAME<"), "blanked everywhere");
        assert!(t.blank.contains("joystick-diagrams"), "other text stays");
        assert!(t.blank.contains("MAIN") && !t.blank.contains("BADGE"), "the corner badges go (either side), the device picture stays");
        let (w, h, px) = t.render(400).unwrap();
        assert_eq!((w, h), (400, 200));
        assert_eq!(px.len(), (w * h * 4) as usize);
    }

    #[test]
    fn a_correction_swaps_so_no_input_is_shown_twice() {
        let slots: Vec<Slot> = ["button12", "button13", "button14"].iter().map(|i| Slot { input: i.to_string(), at: (0.0, 0.0), rect: None, num: None }).collect();
        let mut f = Fixes::new();
        // pressed button13, clicked the box the file calls button12: they swap
        correct(&mut f, &slots, "button12", "button13");
        assert_eq!(effective(&f, "button12"), "button13");
        assert_eq!(effective(&f, "button13"), "button12");
        assert_eq!(effective(&f, "button14"), "button14");
        // and back again: no corrections left
        correct(&mut f, &slots, "button12", "button12");
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn the_pictures_z_is_the_twist_where_the_stick_has_rz() {
        let none = |_: &str| false;
        let axes: Vec<String> = ["x", "y", "rotx", "roty", "rotz", "slider1"].iter().map(|s| s.to_string()).collect();
        assert_eq!(axis_alias("z", Some(&axes), &none), "rotz", "a WarBRD base: twist is Rz");
        let with_z: Vec<String> = ["x", "y", "z"].iter().map(|s| s.to_string()).collect();
        assert_eq!(axis_alias("z", Some(&with_z), &none), "z", "a stick with a real Z keeps it");
        assert_eq!(axis_alias("z", None, &|i: &str| i == "rotz"), "rotz", "not plugged in: by what's bound");
        assert_eq!(axis_alias("z", None, &|i: &str| i == "z"), "z");
        assert_eq!(axis_alias("x", Some(&axes), &none), "x");
    }

    #[test]
    fn the_left_alpha_numbering() {
        let f = alpha_left_fixes();
        assert_eq!(effective(&f, "button14"), "button13", "lower hat up");
        assert_eq!(effective(&f, "button24"), "button21", "encoder up");
        assert_eq!(effective(&f, "button8"), "button8", "the upper hat matches");
        let targets: std::collections::HashSet<&String> = f.values().collect();
        assert_eq!(targets.len(), f.len(), "no two boxes get one input");
        assert!(is_alpha_left("Virpil Constellation ALPHA L.svg") && !is_alpha_left("Virpil Constellation ALPHA Prime L.svg"));
        assert_eq!(known_fixes("Virpil Stick VFX.svg", false).unwrap().get("button2").map(String::as_str), Some("button6"), "the VFX trigger's second stage");
        assert!(known_fixes("Virpil Constellation ALPHA L.svg", false).is_some());
        assert!(known_fixes("Virpil Constellation ALPHA Prime R.svg", false).is_none() && known_fixes("Virpil Stick WarBRD.svg", false).is_none());
        // the same names, made from VIRPIL's maps: numbered right already
        assert!(known_fixes("Virpil Constellation ALPHA L.svg", true).is_none() && known_fixes("Virpil Stick VFX.svg", true).is_none());
    }

    #[test]
    fn a_file_made_from_the_makers_map_is_known_by_its_diagram() {
        let made = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50" content="&lt;mxfile host=&quot;Star-Panel&quot; type=&quot;device&quot;&gt;"><rect x="10" y="10" width="40" height="20" fill="none"/><text x="30" y="23">BUTTON_1</text></svg>"#;
        assert!(parse(made).unwrap().from_maps);
        let downloaded = made.replace("Star-Panel", "Electron");
        assert!(!parse(&downloaded).unwrap().from_maps);
    }

    #[test]
    fn boxes_without_a_number_get_one_by_pressing() {
        // a sheet's row: a narrow number cell, then the binding box; and an axis row with no number cell
        let svg = r#"<svg viewBox="0 0 200 60">
<rect x="10" y="10" width="20" height="16" fill="none"/><text x="20" y="21">NUMBER_A1_B</text>
<rect x="32" y="10" width="120" height="16" fill="none"/><text x="92" y="21">UNSET_A1_B</text>
<rect x="32" y="30" width="120" height="16" fill="none"/><text x="92" y="41">UNSETAX_AX_TWIST</text>
</svg>"#;
        let t = parse(svg).unwrap();
        assert_eq!(t.slots.len(), 2);
        let b = t.slots.iter().find(|s| s.input == "unset:a1_b").unwrap();
        assert_eq!(b.num, Some([10.0, 10.0, 20.0, 16.0]), "the number cell beside it");
        assert_eq!(b.rect, Some([32.0, 10.0, 120.0, 16.0]));
        let ax = t.slots.iter().find(|s| s.input == "unsetax:ax_twist").unwrap();
        assert!(is_unset(&ax.input) && wants_axis(&ax.input) && !wants_axis(&b.input) && ax.num.is_none());
        // the placeholders, number ones too, aren't drawn
        assert!(!t.blank.contains("UNSET_") && !t.blank.contains("NUMBER_") && !t.blank.contains("UNSETAX_"));
        // pressing numbers a box; numbering another with the same control moves the number across
        let mut f = Fixes::new();
        correct(&mut f, &t.slots, "unset:a1_b", "button14");
        assert_eq!(effective(&f, "unset:a1_b"), "button14");
        correct(&mut f, &t.slots, "unsetax:ax_twist", "button14");
        assert_eq!(effective(&f, "unsetax:ax_twist"), "button14");
        assert!(is_unset(effective(&f, "unset:a1_b")), "the first box is back to no number");
    }

    #[test]
    fn a_picture_is_picked_only_when_sure() {
        let dir = std::env::temp_dir().join(format!("sp-templates-{}", std::process::id()));
        let tm = dir.join("thrustmaster");
        let vp = dir.join("virpil");
        std::fs::create_dir_all(&tm).unwrap();
        std::fs::create_dir_all(&vp).unwrap();
        for f in ["Thrustmaster HOTAS Warthog Flight Stick", "Thrustmaster HOTAS Warthog Throttle", "Thrustmaster TWCS Throttle", "Thrustmaster T.16000M Joystick (left-handed)", "Thrustmaster T.16000M Joystick (right-handed)"] {
            std::fs::write(tm.join(format!("{f}.svg")), "").unwrap();
        }
        for f in ["Virpil Stick WarBRD", "Virpil Constellation ALPHA Prime R"] {
            std::fs::write(vp.join(format!("{f}.svg")), "").unwrap();
        }
        let pick = |ids, name: &str| {
            let mut c = choices_in(&dir, ids, name);
            c.truncate(3);
            (sure(&c).map(|c| c.name.clone()), c.iter().map(|c| c.name.clone()).collect::<Vec<_>>())
        };
        // a fixed product by its USB ids, and by its name
        assert_eq!(pick(Some((0x044f, 0x0404)), "Throttle - HOTAS Warthog").0.as_deref(), Some("HOTAS Warthog Throttle"));
        assert_eq!(pick(Some((0x044f, 0x9999)), "TWCS Throttle").0.as_deref(), Some("TWCS Throttle"));
        // both hands share the T.16000M's ids: offered, not picked
        let (s, list) = pick(Some((0x044f, 0xb10a)), "T.16000M");
        assert!(s.is_none() && list[0].starts_with("T.16000M") && list[1].starts_with("T.16000M"));
        // a VIRPIL base says nothing about its grip: only VIRPIL's offered, none picked
        let (s, list) = pick(Some((0x3344, 0x40d5)), "R-VPC WarBRD Base");
        assert!(s.is_none() && list.len() == 2 && list[0] == "Stick WarBRD");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn not_a_device_file() {
        assert!(parse(r#"<svg viewBox="0 0 10 10"><text x="1" y="1">hello</text></svg>"#).is_none());
    }
}

#[cfg(test)]
mod real_file {
    /// JD_FILE=<file.svg> JD_OUT=<out.png> cargo test stick_import::real_file -- --ignored --nocapture
    #[test]
    #[ignore]
    fn read_and_draw() {
        let text = std::fs::read_to_string(std::env::var("JD_FILE").unwrap()).unwrap();
        let t = super::parse(&text).unwrap();
        println!("view {:?}, {} controls", t.view, t.slots.len());
        for s in &t.slots {
            println!("  {:10} at {:?} box {:?}", s.input, s.at, s.rect);
        }
        let (w, h, px) = t.render(823).unwrap();
        image::save_buffer(std::env::var("JD_OUT").unwrap(), &px, w, h, image::ExtendedColorType::Rgba8).unwrap();
    }
}

#[cfg(test)]
mod real_folder {
    /// JD_DIR=<folder of .svg> cargo test stick_import::real_folder -- --ignored --nocapture
    #[test]
    #[ignore]
    fn read_and_draw_all() {
        let dir = std::env::var("JD_DIR").unwrap();
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "svg")).collect();
        files.sort();
        for p in files {
            let text = std::fs::read_to_string(&p).unwrap();
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            // every placeholder-looking text (CAPS_WITH_UNDERSCORES) the importer doesn't take
            let mut unknown = std::collections::BTreeSet::new();
            for part in text.split("<text").skip(1) {
                if let (Some(c), Some(e)) = (part.find('>'), part.find("</text>")) {
                    let t = part[c + 1..e].trim();
                    if t.contains('_') && t.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_') && super::input_of(t).is_none() && super::number_key(t).is_none() {
                        unknown.insert(t.to_string());
                    }
                }
            }
            match super::parse(&text) {
                None => println!("{name}: NOT READ"),
                Some(t) => {
                    let boxless = t.slots.iter().filter(|s| s.rect.is_none()).count();
                    let drawn = t.render(823).map(|(w, h, px)| {
                        let out = format!("{dir}/{name}.png");
                        image::save_buffer(&out, &px, w, h, image::ExtendedColorType::Rgba8).is_ok()
                    });
                    println!("{name}: {} controls, {boxless} without a box, drawn {:?}, unknown {:?}", t.slots.len(), drawn, unknown);
                    // the boxes' inputs and places, for labelling the drawing
                    let list: Vec<String> = t.slots.iter().map(|s| format!("{}\t{}\t{}", s.input, s.at.0, s.at.1)).collect();
                    let _ = std::fs::write(format!("{dir}/{name}.slots.tsv"), list.join("\n"));
                    // and as the file is, numbers showing (for comparing with the maker's map)
                    let raw = super::Template { view: t.view, slots: Vec::new(), blank: text.clone(), from_maps: t.from_maps };
                    if let Some((w, h, px)) = raw.render(1400) {
                        let _ = image::save_buffer(format!("{dir}/{name}.raw.png"), &px, w, h, image::ExtendedColorType::Rgba8);
                    }
                }
            }
        }
    }
}
