//! Atomic hot updates for a fixed group of texture-array icons.
//!
//! A store usually draws a small, fixed set of icons through one
//! [`Batch`]. This module keeps the currently committed [`TextureArray`] and
//! [`Indices`] together. A replacement group is built completely before it is
//! committed: every image must decode and fit, and every stable [`Key`] must
//! resolve to an [`Index`]. If any icon is corrupt, [`IconGroup::update`]
//! returns an error and the previous atlas and indices remain the active set.
//!
//! The existing [`Key`], [`Index`], and [`Batch`] APIs are unchanged. The
//! group only owns the transaction state; drawing still uses
//! [`Batch::new`], [`Batch::add`], and [`Batch::draw`].

use std::path::Path;

use super::{Batch, Index, Indices, Key, Loader, TextureArray};
use crate::graphics::Gpu;
use crate::Result;

/// The number of icons managed by a store icon group.
pub const ICON_COUNT: usize = 3;

/// A stable position in a three-icon group.
///
/// The numeric value is also the position used by the original [`Key`] order
/// when the group was created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconSlot {
    /// The first icon in the group.
    First = 0,
    /// The second icon in the group.
    Second = 1,
    /// The third icon in the group.
    Third = 2,
}

impl IconSlot {
    /// All three slots in display/key order.
    pub const ALL: [IconSlot; ICON_COUNT] =
        [IconSlot::First, IconSlot::Second, IconSlot::Third];

    /// Returns the zero-based slot index.
    pub fn as_usize(self) -> usize {
        self as usize
    }
}

/// The committed result of a successful group update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UpdateReport {
    generation: u64,
    indices: [Index; ICON_COUNT],
}

impl UpdateReport {
    /// Returns the monotonically increasing committed generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns the indices committed for the three slots.
    pub fn indices(&self) -> [Index; ICON_COUNT] {
        self.indices
    }
}

/// A transactional holder for a fixed three-icon texture array.
///
/// Cloning the underlying [`TextureArray`] is cheap because it only clones a
/// GPU handle. An application can therefore retain an old [`TextureArray`] or
/// build an old [`Batch`] before attempting an update; failed candidates never
/// replace the committed set.
#[derive(Debug)]
pub struct IconGroup {
    width: u16,
    height: u16,
    keys: [Key; ICON_COUNT],
    current: IconSet,
    generation: u64,
}

#[derive(Debug, Clone)]
struct IconSet {
    atlas: TextureArray,
    indices: Indices,
    slots: [Index; ICON_COUNT],
}

impl IconGroup {
    /// Loads the initial three-icon group.
    ///
    /// `atlas_size` is the texture-array canvas size passed to [`Loader::new`].
    /// `paths` must be ordered by [`IconSlot::First`], [`IconSlot::Second`],
    /// and [`IconSlot::Third`].
    pub fn load<P>(
        gpu: &mut Gpu,
        atlas_size: (u16, u16),
        paths: [P; ICON_COUNT],
    ) -> Result<Self>
    where
        P: AsRef<Path>,
    {
        let mut loader = Loader::new(atlas_size.0, atlas_size.1);
        let keys = [
            loader.add(paths[0].as_ref().to_path_buf()),
            loader.add(paths[1].as_ref().to_path_buf()),
            loader.add(paths[2].as_ref().to_path_buf()),
        ];
        let current = build_set(gpu, loader, keys)?;

        Ok(Self {
            width: atlas_size.0,
            height: atlas_size.1,
            keys,
            current,
            generation: 0,
        })
    }

    /// Builds a replacement group and commits it only after all three icons
    /// have been built successfully.
    ///
    /// The paths keep the same slot order as the initial load. The stored
    /// [`Key`] values identify those stable slots even though the candidate
    /// [`Indices`] belong to a newly built [`TextureArray`].
    ///
    /// If loading, decoding, packing, or key resolution fails, the current
    /// atlas and indices are left untouched and the error is returned.
    pub fn update<P>(
        &mut self,
        gpu: &mut Gpu,
        paths: [P; ICON_COUNT],
    ) -> Result<UpdateReport>
    where
        P: AsRef<Path>,
    {
        let mut loader = Loader::new(self.width, self.height);
        for path in &paths {
            let _ = loader.add(path.as_ref().to_path_buf());
        }

        // build_set fully constructs and maps the candidate before this
        // assignment. A returned error therefore cannot partially update self.
        let candidate = build_set(gpu, loader, self.keys)?;
        self.current = candidate;
        self.generation = self
            .generation
            .checked_add(1)
            .expect("icon group generation overflow");

        Ok(UpdateReport {
            generation: self.generation,
            indices: self.current.slots,
        })
    }

    /// Returns the currently committed texture array.
    pub fn atlas(&self) -> &TextureArray {
        &self.current.atlas
    }

    /// Returns the complete index collection for the committed atlas.
    pub fn indices(&self) -> &Indices {
        &self.current.indices
    }

    /// Returns the stable [`Key`] for a slot.
    pub fn key(&self, slot: IconSlot) -> Key {
        self.keys[slot.as_usize()]
    }

    /// Returns the committed [`Index`] for a slot.
    pub fn index(&self, slot: IconSlot) -> Index {
        self.current.slots[slot.as_usize()]
    }

    /// Returns all committed slot indices in display order.
    pub fn slot_indices(&self) -> [Index; ICON_COUNT] {
        self.current.slots
    }

    /// Returns the current committed generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Creates a new existing texture-array [`Batch`] for the current atlas.
    ///
    /// This is a convenience constructor; callers can still call
    /// [`Batch::new`] directly with [`IconGroup::atlas`].
    pub fn batch(&self) -> Batch {
        Batch::new(self.current.atlas.clone())
    }
}

fn build_set(
    gpu: &mut Gpu,
    loader: Loader,
    keys: [Key; ICON_COUNT],
) -> Result<IconSet> {
    let task = loader.finish(move |atlas, indices| {
        let slots = [
            indices.get(keys[IconSlot::First.as_usize()])?,
            indices.get(keys[IconSlot::Second.as_usize()])?,
            indices.get(keys[IconSlot::Third.as_usize()])?,
        ];

        Ok(IconSet {
            atlas,
            indices,
            slots,
        })
    });

    task.run(gpu)
}
