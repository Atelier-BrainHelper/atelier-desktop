//! `--stress-databases`: a generated workspace to measure databases and
//! images, the way `--stress` measures pages (see `sample`). It lives in
//! memory only, so it never mixes with real notes, unless `--on-disk` asks
//! for an encrypted database in a temporary folder, as the app keeps a
//! real workspace: reading an image from it then costs what it costs the
//! user (ADR 0021). That folder is emptied at each `--on-disk` launch.
//!
//! It holds four pages, each opened at launch with `--open`:
//!
//! - `--open tasks` (the default): a database of `n` rows
//!   (`--stress-databases <n>`, 10,000 by default) with every common
//!   property type and four views: a table, a board by status, a gallery,
//!   and a table that filters and sorts. `--layout board` (or `gallery`,
//!   `filtered`) puts that view first, so it is the one shown.
//! - `--open inline`: a page holding 20 databases of 200 rows, shown in the
//!   page as tables, boards and galleries in turn.
//! - `--open photos`: a page with a cover and an image block per photo of
//!   `--photos <folder>` (JPEG, PNG, GIF, WebP, HEIC). Without a folder,
//!   generated pictures stand in for photos.
//! - `--open gallery`: a database of pages shown as a gallery, each page
//!   with one of those photos as its cover (`--gallery-pages <n>`, 300 by
//!   default; the photos are used again in turn when there are fewer).
//!
//! Building it prints how long each view of the big database takes to
//! compute, once, outside any frame.
//!
//! ```text
//! cargo run --release -- --stress-databases 50000 --layout board --scroll-test
//! cargo run --release -- --stress-databases --open photos --photos ~/Pictures/Trip
//! cargo run --release -- --stress-databases --open gallery --gallery-pages 500 --photos ~/Pictures/Trip
//! cargo run --release -- --stress-databases --on-disk --open gallery --photos ~/Pictures/Trip
//! ```

use std::path::{Path, PathBuf};
use std::time::Instant;

use atelier_core::{
    AssetId, Block, BlockKind, CalendarDate, DocumentId, Filter, FilterCondition, MAX_IMAGE_BYTES,
    NumberFormat, OptionColor, PageCover, PageIcon, PropertyId, PropertyType, PropertyValue,
    SelectOption, SortDirection, SqlitePageStore, ViewId, ViewLayout, ViewSource, ViewsOwner,
    Workspace, WorkspaceKey,
};

use crate::editor::read_image_file;
use crate::perf;
use crate::sample::{StressRandom, option_ids};

/// Rows of the big database when `--stress-databases` has no number.
pub const DEFAULT_ROW_COUNT: usize = 10_000;

/// Databases shown inside the "inline" page, and rows in each.
const INLINE_DATABASE_COUNT: usize = 20;
const INLINE_DATABASE_ROWS: usize = 200;

/// Pages of the cover gallery when `--gallery-pages` has no number.
pub const DEFAULT_GALLERY_PAGE_COUNT: usize = 300;

/// Rows added between two saves while generating, as the app's autosave
/// would.
const ROWS_BETWEEN_SAVES: usize = 500;

/// The temporary folder of `--on-disk`, emptied at each launch with it.
const ON_DISK_FOLDER: &str = "atelier-stress-on-disk";

/// An empty workspace in an encrypted database, in a temporary folder
/// emptied first (`--on-disk`). Panics if it can't be created: there is
/// nothing to measure then.
fn on_disk_workspace() -> Workspace {
    let folder = std::env::temp_dir().join(ON_DISK_FOLDER);
    // Left by the previous launch, if any.
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("the temporary folder of --on-disk");
    let key = WorkspaceKey::generate().expect("a key for --on-disk");
    let store = SqlitePageStore::open_encrypted(&folder.join("workspace.db"), &key)
        .expect("the database of --on-disk");
    log::info!("stress-databases: on disk in {}", folder.display());
    Workspace::open(store).expect("an empty workspace")
}

/// Most photos read from `--photos`: enough to fill a long page.
const MOST_PHOTOS: usize = 200;

/// Generated pictures when there is no `--photos` folder, and their size:
/// about the pixels of a phone photo shown full width.
const GENERATED_PICTURE_COUNT: usize = 24;
const GENERATED_PICTURE_SIZE: (u32, u32) = (2000, 1500);

/// Which page `--stress-databases` opens first (`--open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartPage {
    /// The big database.
    Tasks,
    /// The page of 20 inline databases.
    Inline,
    /// The page of photos.
    Photos,
    /// The gallery of pages with covers.
    Gallery,
}

/// What `--stress-databases` builds, read from the command line.
#[derive(Clone, Debug)]
pub struct StressDatabases {
    /// Rows of the big database.
    pub row_count: usize,
    /// The page shown first.
    pub start_page: StartPage,
    /// Which view of the big database comes first: "table", "board",
    /// "gallery" or "filtered".
    pub first_view: String,
    /// The folder of photos, if any.
    pub photos: Option<PathBuf>,
    /// Pages of the gallery whose cards show covers.
    pub gallery_page_count: usize,
    /// Whether the workspace is kept in an encrypted database on disk
    /// (`--on-disk`) rather than in memory.
    pub on_disk: bool,
}

impl StressDatabases {
    /// Reads `--stress-databases [n]`, `--open`, `--layout`, `--photos`,
    /// `--gallery-pages` and `--on-disk` from the command line; `None` without
    /// `--stress-databases`.
    pub fn from_args(args: &[String]) -> Option<Self> {
        let position = args.iter().position(|arg| arg == "--stress-databases")?;
        let value_after = |flag: &str| {
            args.iter()
                .position(|arg| arg == flag)
                .and_then(|index| args.get(index + 1))
                .cloned()
        };
        let row_count = args
            .get(position + 1)
            .and_then(|count| count.parse().ok())
            .unwrap_or(DEFAULT_ROW_COUNT);
        let start_page = match value_after("--open").as_deref() {
            Some("inline") => StartPage::Inline,
            Some("photos") => StartPage::Photos,
            Some("gallery") => StartPage::Gallery,
            _ => StartPage::Tasks,
        };
        Some(Self {
            row_count,
            start_page,
            first_view: value_after("--layout").unwrap_or_else(|| "table".to_string()),
            photos: value_after("--photos").map(PathBuf::from),
            gallery_page_count: value_after("--gallery-pages")
                .and_then(|count| count.parse().ok())
                .unwrap_or(DEFAULT_GALLERY_PAGE_COUNT),
            on_disk: args.iter().any(|arg| arg == "--on-disk"),
        })
    }

    /// Builds the workspace, and returns it with the page to show first.
    pub fn build(&self) -> (Workspace, DocumentId) {
        let build_started = Instant::now();
        let mut random = StressRandom(0x5eed_da7a_ba5e_0001);
        let mut workspace = if self.on_disk {
            on_disk_workspace()
        } else {
            Workspace::new()
        };

        let (tasks, views) = add_tasks_database(
            &mut workspace,
            &mut random,
            &format!("Tasks: {} rows", self.row_count),
            self.row_count,
        );
        put_view_first(&mut workspace, tasks, &views, &self.first_view);
        perf::report("big database built", build_started.elapsed());
        time_views(&workspace, tasks, &views);

        let inline_started = Instant::now();
        let inline_page = add_inline_databases(&mut workspace, &mut random);
        perf::report("inline databases built", inline_started.elapsed());

        let photos_started = Instant::now();
        let pictures = match self.photos.as_deref() {
            Some(folder) => read_photos(folder),
            None => generated_pictures(GENERATED_PICTURE_COUNT, GENERATED_PICTURE_SIZE),
        };
        let images = add_images(&mut workspace, pictures);
        let photos_page = add_photos_page(&mut workspace, &images);
        perf::report("photos page built", photos_started.elapsed());

        let gallery_started = Instant::now();
        let gallery = add_cover_gallery(
            &mut workspace,
            &mut random,
            &images,
            self.gallery_page_count,
        );
        perf::report("cover gallery built", gallery_started.elapsed());
        // Everything saved: images are then read from the store, as in a
        // workspace opened from disk.
        if let Err(error) = workspace.save_changes() {
            log::warn!("stress-databases: the workspace can't be saved: {error}");
        }

        perf::report("stress-databases workspace built", build_started.elapsed());
        let start_page = match self.start_page {
            StartPage::Tasks => tasks,
            StartPage::Inline => inline_page,
            StartPage::Photos => photos_page,
            StartPage::Gallery => gallery,
        };
        (workspace, start_page)
    }
}

/// The properties of a generated task database.
struct TaskProperties {
    status: PropertyId,
    priority: PropertyId,
    tags: PropertyId,
    estimate: PropertyId,
    due: PropertyId,
    done: PropertyId,
    notes: PropertyId,
}

/// Adds a top-level database of `row_count` random tasks, with its four
/// views. Returns it and its views by name.
fn add_tasks_database(
    workspace: &mut Workspace,
    random: &mut StressRandom,
    title: &str,
    row_count: usize,
) -> (DocumentId, Vec<(&'static str, ViewId)>) {
    let tasks = workspace.create_database(title);
    workspace.edit_page(tasks, |page| page.icon = Some(PageIcon::emoji("📋")));
    let properties = add_task_properties(workspace, tasks);
    fill_task_rows(workspace, random, tasks, &properties, row_count);

    let priorities = option_ids(workspace, tasks, properties.priority);
    let views = workspace
        .edit_database(tasks, |database, _| {
            let table = database.views()[0].id;
            let board = database.views_mut().add_view(
                "Board",
                ViewLayout::Board {
                    group_by: Some(properties.status),
                },
            );
            let gallery = database
                .views_mut()
                .add_view("Gallery", ViewLayout::Gallery);
            let filtered = database
                .views_mut()
                .add_view("Urgent plans", ViewLayout::Table);
            database.views_mut().add_filter(
                filtered,
                Filter {
                    property: properties.priority,
                    condition: FilterCondition::IsAnyOf(priorities[..2].to_vec()),
                },
            )?;
            database.views_mut().add_filter(
                filtered,
                Filter {
                    property: properties.notes,
                    condition: FilterCondition::TextContains("plan".to_string()),
                },
            )?;
            database
                .views_mut()
                .set_sort(filtered, properties.due, SortDirection::Ascending)?;
            database.views_mut().set_sort(
                filtered,
                properties.estimate,
                SortDirection::Descending,
            )?;
            Ok(vec![
                ("table", table),
                ("board", board),
                ("gallery", gallery),
                ("filtered", filtered),
            ])
        })
        .expect("the views fit the database");
    (tasks, views)
}

/// Moves the view named `name` (among `views`) to the front, so it is the
/// one shown when the database opens. An unknown name changes nothing.
fn put_view_first(
    workspace: &mut Workspace,
    database: DocumentId,
    views: &[(&'static str, ViewId)],
    name: &str,
) {
    if let Some(&(_, view)) = views.iter().find(|(view_name, _)| *view_name == name) {
        workspace
            .edit_database(database, |database, _| {
                database.views_mut().move_view(view, 0)
            })
            .expect("the view exists");
    }
}

/// Adds the properties of a task database: one of each common type.
fn add_task_properties(workspace: &mut Workspace, tasks: DocumentId) -> TaskProperties {
    let mut add = |name: &str, kind: PropertyType| {
        workspace
            .add_property(tasks, name, kind)
            .expect("tasks is a database")
    };
    TaskProperties {
        status: add("Status", PropertyType::status_with_default_options()),
        priority: add(
            "Priority",
            PropertyType::Select {
                options: vec![
                    SelectOption::new("Urgent", OptionColor::Red),
                    SelectOption::new("High", OptionColor::Orange),
                    SelectOption::new("Medium", OptionColor::Yellow),
                    SelectOption::new("Low", OptionColor::Green),
                    SelectOption::new("Someday", OptionColor::Gray),
                ],
            },
        ),
        tags: add(
            "Tags",
            PropertyType::MultiSelect {
                options: vec![
                    SelectOption::new("Design", OptionColor::Purple),
                    SelectOption::new("Code", OptionColor::Blue),
                    SelectOption::new("Docs", OptionColor::Brown),
                    SelectOption::new("Tests", OptionColor::Green),
                    SelectOption::new("Research", OptionColor::Pink),
                    SelectOption::new("Ops", OptionColor::Default),
                ],
            },
        ),
        estimate: add(
            "Estimate",
            PropertyType::Number {
                format: NumberFormat::default(),
            },
        ),
        due: add("Due", PropertyType::Date),
        done: add("Done", PropertyType::Checkbox),
        notes: add("Notes", PropertyType::Text),
    }
}

/// Adds `row_count` rows with random values to a task database. About one
/// cell in ten is left empty, as in real tables.
fn fill_task_rows(
    workspace: &mut Workspace,
    random: &mut StressRandom,
    tasks: DocumentId,
    properties: &TaskProperties,
    row_count: usize,
) {
    let statuses = option_ids(workspace, tasks, properties.status);
    let priorities = option_ids(workspace, tasks, properties.priority);
    let tags = option_ids(workspace, tasks, properties.tags);
    for row_number in 0..row_count {
        // The app saves at least every few seconds, and only saved pages
        // can leave memory: without saving, every page stays in the list
        // of recently used pages, and each change walks the whole list.
        if row_number % ROWS_BETWEEN_SAVES == 0 {
            workspace
                .save_changes()
                .expect("the workspace is in memory");
        }
        let title = format!("Task {row_number}: {}", random.sentence());
        let row = workspace
            .add_database_row(tasks, title)
            .expect("tasks is a database");
        let mut values = vec![
            (
                properties.status,
                PropertyValue::Status(statuses[random.below(statuses.len())]),
            ),
            (
                properties.priority,
                PropertyValue::Select(priorities[random.below(priorities.len())]),
            ),
            (
                properties.estimate,
                PropertyValue::Number(random.below(40) as f64 / 2.),
            ),
            (
                properties.done,
                PropertyValue::Checkbox(random.below(3) == 0),
            ),
            (properties.notes, PropertyValue::Text(random.sentence())),
        ];
        let first_tag = random.below(tags.len());
        let second_tag = random.below(tags.len());
        let row_tags = if first_tag == second_tag {
            vec![tags[first_tag]]
        } else {
            vec![tags[first_tag], tags[second_tag]]
        };
        values.push((properties.tags, PropertyValue::MultiSelect(row_tags)));
        let month = 1 + random.below(12) as u8;
        let day = 1 + random.below(28) as u8;
        if let Some(due) = CalendarDate::new(2026, month, day) {
            values.push((
                properties.due,
                PropertyValue::Date {
                    start: due,
                    end: None,
                    reminder: None,
                },
            ));
        }
        for (property, value) in values {
            if random.below(10) == 0 {
                continue;
            }
            workspace
                .set_property_value(row, property, value)
                .expect("generated values fit their properties");
        }
    }
}

/// Prints how long the big database's views take to compute, once: the
/// rows each view shows, and the board's columns. This is the work a frame
/// does for each database it shows.
fn time_views(workspace: &Workspace, tasks: DocumentId, views: &[(&'static str, ViewId)]) {
    if !perf::enabled() {
        return;
    }
    let today = CalendarDate::today();
    let Some(database) = workspace.database(tasks) else {
        return;
    };
    for &(name, view_id) in views {
        let Some(view) = database.view(view_id) else {
            continue;
        };
        let started = Instant::now();
        let shown = workspace
            .rows_in_view(tasks, view_id, today)
            .map_or(0, |rows| rows.len());
        perf::report(
            &format!("rows of the \"{name}\" view ({shown} shown)"),
            started.elapsed(),
        );
        if matches!(view.layout, ViewLayout::Board { .. }) {
            let started = Instant::now();
            let columns = workspace
                .board_columns(tasks, view, today)
                .map_or(0, |columns| columns.len());
            perf::report(
                &format!("columns of the \"{name}\" view ({columns} columns)"),
                started.elapsed(),
            );
        }
    }
}

/// Adds the page holding [`INLINE_DATABASE_COUNT`] databases shown in it,
/// as tables, boards and galleries in turn. Returns it.
fn add_inline_databases(workspace: &mut Workspace, random: &mut StressRandom) -> DocumentId {
    let page = workspace.create_page(format!(
        "Inline databases: {INLINE_DATABASE_COUNT} × {INLINE_DATABASE_ROWS} rows"
    ));
    workspace.edit_page(page, |page| page.icon = Some(PageIcon::emoji("🗂️")));
    let layouts = [
        ViewLayout::Table,
        ViewLayout::Board { group_by: None },
        ViewLayout::Gallery,
    ];
    for database_number in 0..INLINE_DATABASE_COUNT {
        let last_block = workspace.page(page).map_or(0, |page| page.blocks.len() - 1);
        let Ok((database, block)) = workspace.create_database_view(
            page,
            last_block,
            ViewSource::New {
                title: format!("Inline {database_number}"),
            },
        ) else {
            continue;
        };
        let properties = add_task_properties(workspace, database);
        fill_task_rows(
            workspace,
            random,
            database,
            &properties,
            INLINE_DATABASE_ROWS,
        );
        let layout = layouts[database_number % layouts.len()];
        // The block shows its own views (ADR 0023): its layout is set there.
        let owner = ViewsOwner::Block {
            page,
            block,
            database,
        };
        let Some(first_view) = workspace.views(owner).map(|views| views[0].id) else {
            continue;
        };
        workspace
            .edit_views(owner, |views| views.set_view_layout(first_view, layout))
            .expect("a task database can show any layout");
    }
    page
}

/// Adds `pictures` to the workspace's images, and returns their ids. A
/// picture the workspace refuses is left out.
fn add_images(workspace: &mut Workspace, pictures: Vec<Vec<u8>>) -> Vec<AssetId> {
    let total_bytes: usize = pictures.iter().map(Vec::len).sum();
    log::info!(
        "stress-databases: {} pictures, {:.1} MB in all",
        pictures.len(),
        total_bytes as f64 / 1_000_000.
    );
    pictures
        .into_iter()
        .filter_map(|bytes| workspace.add_image(bytes).ok())
        .collect()
}

/// Adds the page of photos: the first image as its cover, then each image
/// as an image block under a line of text. Returns it.
fn add_photos_page(workspace: &mut Workspace, images: &[AssetId]) -> DocumentId {
    let page = workspace.create_page(format!("Photos: {} images", images.len()));
    for (picture_number, &image) in images.iter().enumerate() {
        workspace.edit_page(page, |page| {
            let last_block = page.blocks.len() - 1;
            let image_block = page.place_image_block(last_block, image);
            page.blocks.insert(
                image_block + 1,
                Block::new(BlockKind::Paragraph, format!("Photo {picture_number}")),
            );
        });
    }
    workspace.edit_page(page, |page| {
        page.icon = Some(PageIcon::emoji("📷"));
        page.cover = images.first().copied().map(PageCover::centered);
    });
    page
}

/// Adds a database of `page_count` task pages shown as a gallery, each page
/// with one of `images` as its cover, in turn (none without images).
/// Returns it.
fn add_cover_gallery(
    workspace: &mut Workspace,
    random: &mut StressRandom,
    images: &[AssetId],
    page_count: usize,
) -> DocumentId {
    let (gallery, views) = add_tasks_database(
        workspace,
        random,
        &format!("Gallery: {page_count} pages with covers"),
        page_count,
    );
    put_view_first(workspace, gallery, &views, "gallery");
    workspace.edit_page(gallery, |page| page.icon = Some(PageIcon::emoji("🖼️")));
    if images.is_empty() {
        return gallery;
    }
    let rows = workspace
        .open_database(gallery)
        .map(|database| database.source().rows().to_vec())
        .unwrap_or_default();
    for (page_number, row) in rows.into_iter().enumerate() {
        let cover = images[page_number % images.len()];
        workspace.edit_page(row, |page| page.cover = Some(PageCover::centered(cover)));
        if page_number % ROWS_BETWEEN_SAVES == 0 {
            workspace
                .save_changes()
                .expect("the workspace is in memory");
        }
    }
    gallery
}

/// The photos of `folder`, sorted by name, at most [`MOST_PHOTOS`]. HEIC
/// photos are turned into JPEG, as when the user adds them; files that
/// aren't images, or too big for the workspace, are skipped.
fn read_photos(folder: &Path) -> Vec<Vec<u8>> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        log::warn!("stress-databases: can't read {}", folder.display());
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    let mut skipped = 0;
    let mut photos = Vec::new();
    for path in paths {
        if photos.len() == MOST_PHOTOS {
            break;
        }
        match read_image_file(&path) {
            Ok(bytes)
                if atelier_core::ImageKind::of(&bytes).is_some()
                    && bytes.len() <= MAX_IMAGE_BYTES =>
            {
                photos.push(bytes)
            }
            _ => skipped += 1,
        }
    }
    if skipped > 0 {
        log::info!("stress-databases: {skipped} files skipped (not images, or too big)");
    }
    photos
}

/// `count` pictures of `size` made up on the spot, when there is no folder
/// of photos: soft gradients of different colors, saved as PNG.
fn generated_pictures(count: usize, (width, height): (u32, u32)) -> Vec<Vec<u8>> {
    (0..count)
        .map(|picture_number| {
            let hue_shift = (picture_number * 37 % 256) as u8;
            let mut pixels = Vec::with_capacity((width * height * 3) as usize);
            for y in 0..height {
                for x in 0..width {
                    let across = (x * 255 / width) as u8;
                    let down = (y * 255 / height) as u8;
                    pixels.extend_from_slice(&[
                        across.wrapping_add(hue_shift),
                        down,
                        255 - across / 2,
                    ]);
                }
            }
            png::encode_rgb(width, height, &pixels)
        })
        .collect()
}

/// The smallest PNG writer that works: no compression ("stored" blocks),
/// which is valid PNG and enough for test pictures. Avoids a dependency.
mod png {
    /// A PNG file of `width` × `height` pixels, `pixels` holding 3 bytes
    /// (red, green, blue) per pixel, row after row.
    pub(super) fn encode_rgb(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
        let row_length = width as usize * 3;
        // Each row starts with its filter type: 0, none.
        let mut raw = Vec::with_capacity(pixels.len() + height as usize);
        for row in pixels.chunks(row_length) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut header = Vec::with_capacity(13);
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        // 8 bits per channel, color type 2 (RGB), default compression,
        // filtering and no interlacing.
        header.extend_from_slice(&[8, 2, 0, 0, 0]);

        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        write_chunk(&mut file, b"IHDR", &header);
        write_chunk(&mut file, b"IDAT", &zlib_stored(&raw));
        write_chunk(&mut file, b"IEND", &[]);
        file
    }

    /// One chunk: its length, its type, its data and their CRC.
    fn write_chunk(file: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        file.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = file.len();
        file.extend_from_slice(kind);
        file.extend_from_slice(data);
        let crc = crc32(&file[start..]);
        file.extend_from_slice(&crc.to_be_bytes());
    }

    /// `data` in a zlib stream of uncompressed blocks.
    fn zlib_stored(data: &[u8]) -> Vec<u8> {
        const MOST_PER_BLOCK: usize = 65_535;
        let mut stream = vec![0x78, 0x01];
        let block_count = data.len().div_ceil(MOST_PER_BLOCK).max(1);
        for (block_number, block) in data.chunks(MOST_PER_BLOCK).enumerate() {
            let is_last = block_number + 1 == block_count;
            stream.push(u8::from(is_last));
            let length = block.len() as u16;
            stream.extend_from_slice(&length.to_le_bytes());
            stream.extend_from_slice(&(!length).to_le_bytes());
            stream.extend_from_slice(block);
        }
        stream.extend_from_slice(&adler32(data).to_be_bytes());
        stream
    }

    /// The CRC-32 of PNG chunks.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffff_u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    /// The Adler-32 checksum that ends a zlib stream.
    fn adler32(bytes: &[u8]) -> u32 {
        const MODULO: u32 = 65_521;
        let (mut low, mut high) = (1_u32, 0_u32);
        for &byte in bytes {
            low = (low + u32::from(byte)) % MODULO;
            high = (high + low) % MODULO;
        }
        (high << 16) | low
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_generated_png_is_read_back_with_its_size() {
            // 300 × 400 pixels: more than one stored block of 65,535 bytes.
            let pixels = vec![200; 300 * 400 * 3];
            let file = encode_rgb(300, 400, &pixels);
            assert_eq!(atelier_core::image_size(&file), Some((300, 400)));
            assert_eq!(
                atelier_core::ImageKind::of(&file),
                Some(atelier_core::ImageKind::Png)
            );
        }

        #[test]
        fn checksums_match_known_values() {
            assert_eq!(crc32(b"IEND"), 0xae42_6082);
            assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_command_line_picks_rows_page_view_and_photos() {
        let stress = StressDatabases::from_args(&args(
            "atelier --stress-databases 500 --open photos --layout board --photos /tmp/trip",
        ))
        .expect("asked for");
        assert_eq!(stress.row_count, 500);
        assert_eq!(stress.start_page, StartPage::Photos);
        assert_eq!(stress.first_view, "board");
        assert_eq!(stress.photos, Some(PathBuf::from("/tmp/trip")));
        assert_eq!(stress.gallery_page_count, DEFAULT_GALLERY_PAGE_COUNT);
        assert!(!stress.on_disk, "in memory unless asked");
        let on_disk =
            StressDatabases::from_args(&args("atelier --stress-databases --on-disk")).unwrap();
        assert!(on_disk.on_disk);
    }

    #[test]
    fn without_a_number_the_big_database_has_the_default_rows() {
        let stress =
            StressDatabases::from_args(&args("atelier --stress-databases --scroll-test")).unwrap();
        assert_eq!(stress.row_count, DEFAULT_ROW_COUNT);
        assert_eq!(stress.start_page, StartPage::Tasks);
        assert!(StressDatabases::from_args(&args("atelier --stress")).is_none());
    }

    #[test]
    fn the_board_view_can_come_first() {
        let mut workspace = Workspace::new();
        let mut random = StressRandom(1);
        let (tasks, views) = add_tasks_database(&mut workspace, &mut random, "Tasks", 50);
        put_view_first(&mut workspace, tasks, &views, "board");
        let database = workspace.database(tasks).unwrap();
        assert_eq!(database.source().rows().len(), 50);
        assert!(matches!(
            database.views()[0].layout,
            ViewLayout::Board { group_by: Some(_) }
        ));
    }

    /// Builds a cover gallery of `page_count` pages from `images`, and
    /// checks every page got a cover, in turn, and the gallery comes first.
    fn check_cover_gallery(workspace: &mut Workspace, images: &[AssetId], page_count: usize) {
        let mut random = StressRandom(7);
        let gallery = add_cover_gallery(workspace, &mut random, images, page_count);
        let database = workspace.open_database(gallery).unwrap();
        assert_eq!(database.views()[0].layout, ViewLayout::Gallery);
        let rows = database.source().rows().to_vec();
        assert_eq!(rows.len(), page_count);
        for (page_number, row) in rows.into_iter().enumerate() {
            assert_eq!(
                workspace.info(row).and_then(|info| info.cover),
                Some(images[page_number % images.len()]),
                "page {page_number}"
            );
        }
    }

    #[test]
    fn hundreds_of_gallery_pages_take_the_pictures_in_turn_as_covers() {
        let mut workspace = Workspace::new();
        let images = add_images(&mut workspace, generated_pictures(7, (16, 9)));
        assert_eq!(images.len(), 7);
        check_cover_gallery(&mut workspace, &images, 300);
    }

    #[test]
    fn a_folder_gives_its_images_and_skips_other_files() {
        let folder = std::env::temp_dir().join(format!(
            "atelier-stress-photos-{}",
            atelier_core::AssetId::new().0
        ));
        std::fs::create_dir_all(&folder).unwrap();
        for (number, picture) in generated_pictures(3, (8, 8)).into_iter().enumerate() {
            std::fs::write(folder.join(format!("photo-{number}.png")), picture).unwrap();
        }
        std::fs::write(folder.join("notes.txt"), "not an image").unwrap();
        let photos = read_photos(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(photos.len(), 3);
    }

    /// The same gallery with real photos, from the folder in the
    /// `ATELIER_PHOTOS` environment variable. Slow (it reads the photos),
    /// so only run on demand:
    ///
    /// ```text
    /// ATELIER_PHOTOS=~/Pictures/Trip cargo test --release -- --ignored gallery_of_real_photos
    /// ```
    #[test]
    #[ignore = "reads a folder of photos given by ATELIER_PHOTOS"]
    fn a_gallery_of_real_photos_fills_hundreds_of_pages() {
        let folder = std::env::var("ATELIER_PHOTOS").expect("ATELIER_PHOTOS names a folder");
        let mut workspace = Workspace::new();
        let images = add_images(&mut workspace, read_photos(Path::new(&folder)));
        assert!(!images.is_empty(), "the folder holds photos");
        check_cover_gallery(&mut workspace, &images, 500);
    }
}
