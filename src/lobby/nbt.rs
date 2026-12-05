//! Text components in the network NBT form the play phase uses.

/// A chat component: plain `text`, or a `translate` key with `with` arguments.
#[derive(Default)]
pub struct Component<'a> {
    pub text: &'a str,
    pub translate: &'a str,
    pub color: &'a str,
    pub with: &'a [&'a str],
}

impl Component<'_> {
    pub fn nbt(&self) -> Vec<u8> {
        let mut out = vec![0x0a];
        string(&mut out, "text", self.text, self.translate.is_empty());
        string(&mut out, "translate", self.translate, false);
        string(&mut out, "color", self.color, false);
        if !self.with.is_empty() {
            out.push(0x09);
            name(&mut out, "with");
            out.push(0x08);
            out.extend((self.with.len() as u32).to_be_bytes());
            for arg in self.with {
                name(&mut out, arg);
            }
        }
        out.push(0x00);
        out
    }
}

fn string(out: &mut Vec<u8>, key: &str, value: &str, always: bool) {
    if value.is_empty() && !always {
        return;
    }
    out.push(0x08);
    name(out, key);
    name(out, value);
}

fn name(out: &mut Vec<u8>, value: &str) {
    let encoded = java_utf(value);
    out.extend((encoded.len() as u16).to_be_bytes());
    out.extend(encoded);
}

/// Java's modified UTF-8: NUL as two bytes and supplementary characters as surrogate pairs.
pub fn java_utf(value: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\0' => out.extend([0xc0, 0x80]),
            c if u32::from(c) > 0xffff => {
                for half in c.encode_utf16(&mut [0; 2]) {
                    out.extend([
                        0xe0 | (*half >> 12) as u8,
                        0x80 | (*half >> 6) as u8 & 0x3f,
                        0x80 | *half as u8 & 0x3f,
                    ]);
                }
            }
            c => out.extend(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    out
}
