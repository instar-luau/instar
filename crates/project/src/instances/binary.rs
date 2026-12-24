use std::{borrow::Cow, collections::HashMap};

use foldhash::fast::RandomState;

use super::node::Node;

const SIGNATURE: &[u8] = b"<roblox!\x89\xff\r\n\x1a\n\x00\x00";
const ZSTANDARD: &[u8] = b"\x28\xb5\x2f\xfd";
const NAME: &[u8] = b"\x04\x00\x00\x00Name";
const LABEL: &[u8] = b"Name";
const HEADER_LIMIT: usize = 32;
const LENGTH_STEP: usize = 255;
const ROOT: i32 = -1;

pub(crate) fn parse(source: &[u8]) -> Result<Node, String> {
    let malformed = || "The file is truncated or malformed.".to_owned();
    let chunks = chunks(source).ok_or_else(malformed)?;

    let mut classes = Vec::new();
    let mut parents = Vec::new();

    for chunk in &chunks {
        match chunk.name {
            b"INST" => classes.push(Class::read(chunk).ok_or_else(malformed)?),
            b"PRNT" => parents = relations(chunk).ok_or_else(malformed)?,
            _ => {}
        }
    }

    let mut roots = parents
        .iter()
        .filter(|(_, parent)| *parent == ROOT)
        .map(|(instance, _)| *instance);

    let (Some(root), None) = (roots.next(), roots.next()) else {
        return Err("Models need exactly one top-level instance.".to_owned());
    };

    let count = classes.iter().map(|class| class.instances.len()).sum();
    let mut instances = Instances::with_capacity_and_hasher(count, RandomState::default());

    for class in &classes {
        for instance in &class.instances {
            instances.insert(
                *instance,
                Instance {
                    name: Cow::Borrowed(class.name.as_str()),
                    class: &class.name,
                    children: Vec::new(),
                },
            );
        }
    }

    for chunk in chunks.iter().filter(|chunk| chunk.can_hold_names()) {
        names(chunk, &classes, &mut instances).ok_or_else(malformed)?;
    }

    for (instance, parent) in &parents {
        if *parent != ROOT {
            instances
                .get_mut(parent)
                .ok_or_else(malformed)?
                .children
                .push(*instance);
        }
    }

    node(root, &mut instances).ok_or_else(malformed)
}

type Instances<'class> = HashMap<i32, Instance<'class>, RandomState>;

struct Instance<'class> {
    name: Cow<'class, str>,
    class: &'class str,
    children: Vec<i32>,
}

fn node(instance: i32, instances: &mut Instances<'_>) -> Option<Node> {
    let instance = instances.remove(&instance)?;

    let children = instance
        .children
        .into_iter()
        .map(|child| node(child, instances))
        .collect::<Option<_>>()?;

    Some(Node {
        name: instance.name.into_owned(),
        class: instance.class.to_owned(),
        file_paths: Vec::new(),
        children,
    })
}

struct Class {
    identifier: u32,
    name: String,
    instances: Vec<i32>,
}

impl Class {
    fn read(chunk: &Chunk<'_>) -> Option<Self> {
        let contents = chunk.contents()?;
        let mut reader = Reader(&contents);
        let identifier = reader.number()?;
        let name = reader.text()?;
        reader.take(1)?;
        let count = reader.number()?;

        Some(Self {
            identifier,
            name,
            instances: reader.references(count)?,
        })
    }
}

fn names(chunk: &Chunk<'_>, classes: &[Class], instances: &mut Instances<'_>) -> Option<()> {
    let contents = chunk.contents()?;
    let mut reader = Reader(&contents);
    let identifier = reader.number()?;

    if !reader.0.starts_with(NAME) {
        return Some(());
    }

    reader.take(NAME.len() + 1)?;

    let class = classes
        .iter()
        .find(|class| class.identifier == identifier)?;

    for instance in &class.instances {
        instances.get_mut(instance)?.name = Cow::Owned(reader.text()?);
    }

    Some(())
}

fn relations(chunk: &Chunk<'_>) -> Option<Vec<(i32, i32)>> {
    let contents = chunk.contents()?;
    let mut reader = Reader(&contents);
    reader.take(1)?;
    let count = reader.number()?;
    let instances = reader.references(count)?;
    let parents = reader.references(count)?;

    Some(instances.into_iter().zip(parents).collect())
}

struct Chunk<'source> {
    name: &'source [u8],
    stored: &'source [u8],
    length: usize,
    is_compressed: bool,
}

impl<'source> Chunk<'source> {
    fn can_hold_names(&self) -> bool {
        if self.name != b"PROP" {
            return false;
        }

        if !self.is_compressed || self.stored.starts_with(ZSTANDARD) {
            return true;
        }

        let header = HEADER_LIMIT + self.stored.len() / LENGTH_STEP;

        self.stored[..header.min(self.stored.len())]
            .windows(LABEL.len())
            .any(|window| window == LABEL)
    }

    fn contents(&self) -> Option<Cow<'source, [u8]>> {
        if !self.is_compressed {
            return Some(Cow::Borrowed(self.stored));
        }

        let contents = if self.stored.starts_with(ZSTANDARD) {
            zstd::bulk::decompress(self.stored, self.length).ok()
        } else {
            lz4_flex::block::decompress(self.stored, self.length).ok()
        };

        contents.map(Cow::Owned)
    }
}

fn chunks(source: &[u8]) -> Option<Vec<Chunk<'_>>> {
    let mut reader = Reader(source);
    let mut chunks = Vec::new();

    if reader.take(SIGNATURE.len())? != SIGNATURE {
        return None;
    }

    reader.take(16)?;

    loop {
        let name = reader.take(4)?;
        let compressed = usize::try_from(reader.number()?).ok()?;
        let length = usize::try_from(reader.number()?).ok()?;
        reader.take(4)?;

        if name == b"END\0" {
            return Some(chunks);
        }

        let is_compressed = compressed != 0;

        chunks.push(Chunk {
            name,
            stored: reader.take(if is_compressed { compressed } else { length })?,
            length,
            is_compressed,
        });
    }
}

struct Reader<'source>(&'source [u8]);

impl<'source> Reader<'source> {
    fn take(&mut self, length: usize) -> Option<&'source [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;

        Some(taken)
    }

    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn text(&mut self) -> Option<String> {
        let length = usize::try_from(self.number()?).ok()?;

        Some(String::from_utf8_lossy(self.take(length)?).into_owned())
    }

    fn references(&mut self, count: u32) -> Option<Vec<i32>> {
        let count = usize::try_from(count).ok()?;
        let bytes = self.take(count.checked_mul(4)?)?;
        let mut previous = 0_i32;

        Some(
            (0..count)
                .map(|index| {
                    let encoded = u32::from_be_bytes([
                        bytes[index],
                        bytes[count + index],
                        bytes[2 * count + index],
                        bytes[3 * count + index],
                    ]);

                    let difference = (encoded >> 1) ^ (encoded & 1).wrapping_neg();
                    previous = previous.wrapping_add(difference.cast_signed());

                    previous
                })
                .collect(),
        )
    }
}
