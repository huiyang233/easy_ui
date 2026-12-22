//! Real STM32F407 4-bit SDIO + FAT16/FAT32 (`embedded-sdmmc`) card driver
//! for the onboard MicroSD (TF) slot on RT-Thread Spark V1 (`PC8..PC12`, `PD2`).

extern crate alloc;

use alloc::vec::Vec as AllocVec;
use core::cell::RefCell;

use defmt::{info, warn};
use embassy_futures::block_on;
use embassy_stm32::sdmmc::Sdmmc;
use embassy_stm32::sdmmc::sd::{Addressable, Card, CmdBlock, DataBlock, StorageDevice};
use embassy_stm32::time::Hertz;
use embedded_sdmmc::{
    Block, BlockCount, BlockDevice, BlockIdx, Mode, TimeSource, Timestamp, VolumeIdx, VolumeManager,
};
use heapless::{String, Vec};

/// Maximum number of files listed from the SD card root directory.
pub const MAX_SD_FILES: usize = 32;

/// Recognized file types in the Album browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Bmp,
    Jpg,
    Png,
    Text,
    Unsupported,
}

impl FileKind {
    pub fn from_name(name: &str) -> Self {
        let ext = name.rsplit('.').next().unwrap_or("");
        if ext.eq_ignore_ascii_case("bmp") {
            Self::Bmp
        } else if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
            Self::Jpg
        } else if ext.eq_ignore_ascii_case("png") {
            Self::Png
        } else if ext.eq_ignore_ascii_case("txt")
            || ext.eq_ignore_ascii_case("md")
            || ext.eq_ignore_ascii_case("log")
            || ext.eq_ignore_ascii_case("ini")
            || ext.eq_ignore_ascii_case("csv")
            || ext.eq_ignore_ascii_case("json")
            || ext.eq_ignore_ascii_case("cfg")
        {
            Self::Text
        } else {
            Self::Unsupported
        }
    }

    pub const fn tag(self) -> &'static str {
        match self {
            Self::Bmp => "BMP",
            Self::Jpg => "JPG",
            Self::Png => "PNG",
            Self::Text => "TXT",
            Self::Unsupported => "???",
        }
    }
}

/// Metadata for a single file on the SD card.
#[derive(Clone, Debug)]
pub struct SdFileEntry {
    pub name: String<24>,
    pub size: u32,
    pub kind: FileKind,
}

#[derive(Clone, Copy, Debug, defmt::Format)]
pub enum SdError {
    NoCard,
    IoError,
    VolumeError,
    FileNotFound,
    FileTooLarge,
}

struct DummyTimeSource;

impl TimeSource for DummyTimeSource {
    fn get_timestamp(&self) -> Timestamp {
        Timestamp {
            year_since_1970: 56,
            zero_indexed_month: 11,
            zero_indexed_day: 21,
            hours: 12,
            minutes: 0,
            seconds: 0,
        }
    }
}

/// Adapter bridging `embassy_stm32::sdmmc::sd::StorageDevice` to `embedded_sdmmc::BlockDevice`.
struct SdioBlockDev<'a, 'b, 'c> {
    dev: RefCell<StorageDevice<'a, 'b, Card>>,
    _marker: core::marker::PhantomData<&'c ()>,
}

impl<'a, 'b, 'c> BlockDevice for SdioBlockDev<'a, 'b, 'c> {
    type Error = SdError;

    fn read(
        &self,
        blocks: &mut [Block],
        start_block_idx: BlockIdx,
        _reason: &str,
    ) -> Result<(), Self::Error> {
        let mut dev = self.dev.borrow_mut();
        let mut aligned = DataBlock([0u32; 128]);
        for (i, blk) in blocks.iter_mut().enumerate() {
            let lba = start_block_idx.0.saturating_add(i as u32);
            block_on(dev.read_block(lba, &mut aligned)).map_err(|_| SdError::IoError)?;
            for (word_idx, &word) in aligned.0.iter().enumerate() {
                let bytes = word.to_le_bytes();
                let off = word_idx * 4;
                blk.contents[off..off + 4].copy_from_slice(&bytes);
            }
        }
        Ok(())
    }

    fn write(&self, blocks: &[Block], start_block_idx: BlockIdx) -> Result<(), Self::Error> {
        let mut dev = self.dev.borrow_mut();
        let mut aligned = DataBlock([0u32; 128]);
        for (i, blk) in blocks.iter().enumerate() {
            let lba = start_block_idx.0.saturating_add(i as u32);
            for (word_idx, slot) in aligned.0.iter_mut().enumerate() {
                let off = word_idx * 4;
                *slot = u32::from_le_bytes([
                    blk.contents[off],
                    blk.contents[off + 1],
                    blk.contents[off + 2],
                    blk.contents[off + 3],
                ]);
            }
            block_on(dev.write_block(lba, &aligned)).map_err(|_| SdError::IoError)?;
        }
        Ok(())
    }

    fn num_blocks(&self) -> Result<BlockCount, Self::Error> {
        let dev = self.dev.borrow();
        let card = dev.card();
        Ok(BlockCount((card.size() / 512) as u32))
    }
}

/// High-level SD card manager for listing and reading files from FAT16/FAT32.
pub struct SdCardManager<'d> {
    sdmmc: Sdmmc<'d>,
    mounted: bool,
}

impl<'d> SdCardManager<'d> {
    pub fn new(sdmmc: Sdmmc<'d>) -> Self {
        Self {
            sdmmc,
            mounted: false,
        }
    }

    /// Probes the SD card over 4-bit SDIO (12 MHz).
    #[allow(dead_code)]
    pub async fn init_card(&mut self) -> Result<(), SdError> {
        let mut cmd_block = CmdBlock([0u32; 16]);
        match StorageDevice::new_sd_card(&mut self.sdmmc, &mut cmd_block, Hertz(12_000_000)).await {
            Ok(dev) => {
                info!("SDIO card mounted! Size = {} MB", dev.card().size() / (1024 * 1024));
                self.mounted = true;
                Ok(())
            }
            Err(_) => {
                warn!("SDIO card init failed (no card inserted?)");
                self.mounted = false;
                Err(SdError::NoCard)
            }
        }
    }

    pub const fn is_mounted(&self) -> bool {
        self.mounted
    }

    /// Lists up to `MAX_SD_FILES` regular files in the root directory of Partition 0.
    pub async fn list_root_files(&mut self) -> Result<Vec<SdFileEntry, MAX_SD_FILES>, SdError> {
        let mut cmd_block = CmdBlock([0u32; 16]);
        let storage = StorageDevice::new_sd_card(&mut self.sdmmc, &mut cmd_block, Hertz(12_000_000))
            .await
            .map_err(|_| {
                self.mounted = false;
                SdError::NoCard
            })?;
        self.mounted = true;

        let dev = SdioBlockDev {
            dev: RefCell::new(storage),
            _marker: core::marker::PhantomData,
        };
        let mut vm = VolumeManager::new(dev, DummyTimeSource);
        let mut volume = vm
            .open_volume(VolumeIdx(0))
            .map_err(|_| SdError::VolumeError)?;
        let mut root_dir = volume.open_root_dir().map_err(|_| SdError::VolumeError)?;

        let mut files: Vec<SdFileEntry, MAX_SD_FILES> = Vec::new();
        let _ = root_dir.iterate_dir(|entry| {
            if files.len() >= MAX_SD_FILES {
                return;
            }
            if entry.attributes.is_directory()
                || entry.attributes.is_volume()
                || entry.attributes.is_hidden()
            {
                return;
            }
            let mut name: String<24> = String::new();
            let base = entry.name.base_name();
            let ext = entry.name.extension();
            for &b in base {
                if b != b' ' && b != 0 {
                    let _ = name.push(b as char);
                }
            }
            let has_ext = ext.iter().any(|&b| b != b' ' && b != 0);
            if has_ext {
                let _ = name.push('.');
                for &b in ext {
                    if b != b' ' && b != 0 {
                        let _ = name.push(b as char);
                    }
                }
            }
            if name.is_empty() {
                return;
            }
            let kind = FileKind::from_name(name.as_str());
            let _ = files.push(SdFileEntry {
                name,
                size: entry.size,
                kind,
            });
        });

        info!("SDIO: listed {} files from root", files.len());
        Ok(files)
    }

    /// Reads up to `max_bytes` of a root file into a newly allocated `Vec<u8>`.
    pub async fn read_file_bytes(
        &mut self,
        filename: &str,
        max_bytes: usize,
    ) -> Result<AllocVec<u8>, SdError> {
        let mut cmd_block = CmdBlock([0u32; 16]);
        let storage = StorageDevice::new_sd_card(&mut self.sdmmc, &mut cmd_block, Hertz(12_000_000))
            .await
            .map_err(|_| {
                self.mounted = false;
                SdError::NoCard
            })?;
        self.mounted = true;

        let dev = SdioBlockDev {
            dev: RefCell::new(storage),
            _marker: core::marker::PhantomData,
        };
        let mut vm = VolumeManager::new(dev, DummyTimeSource);
        let mut volume = vm
            .open_volume(VolumeIdx(0))
            .map_err(|_| SdError::VolumeError)?;
        let mut root_dir = volume.open_root_dir().map_err(|_| SdError::VolumeError)?;
        let mut file = root_dir
            .open_file_in_dir(filename, Mode::ReadOnly)
            .map_err(|_| SdError::FileNotFound)?;

        let file_len = file.length() as usize;
        if file_len > max_bytes {
            return Err(SdError::FileTooLarge);
        }

        let mut out = AllocVec::new();
        out.try_reserve_exact(file_len)
            .map_err(|_| SdError::FileTooLarge)?;
        out.resize(file_len, 0);

        let mut offset = 0usize;
        while offset < file_len {
            let n = file
                .read(&mut out[offset..])
                .map_err(|_| SdError::IoError)?;
            if n == 0 {
                break;
            }
            offset += n;
        }
        out.truncate(offset);
        Ok(out)
    }
}
