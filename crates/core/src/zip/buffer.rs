//! zip 9 分两趟读取中央目录，逐条在固定头和变长字段之间跳转。
//! BufReader::seek 会丢弃预读数据。用 seek_relative 复用窗口，并在内存中跟踪逻辑位置。

use std::io::{self, BufReader, Read, Seek, SeekFrom};

pub(crate) struct ZipBuffer<R> {
    reader: BufReader<R>,
    position: u64,
}

impl<R: Read> ZipBuffer<R> {
    /// 只接收新打开或已经回到起点的流。
    pub(crate) fn from_start(reader: R) -> Self {
        Self {
            reader: BufReader::with_capacity(8 * 1024, reader),
            position: 0,
        }
    }
}

impl<R: Read> Read for ZipBuffer<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.reader.read(buf)?;
        self.position += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for ZipBuffer<R> {
    fn stream_position(&mut self) -> io::Result<u64> {
        Ok(self.position)
    }

    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let target = match pos {
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(_) => None,
        };
        if let Some(offset) = target {
            let delta = i128::from(offset) - i128::from(self.position);
            if let Ok(delta) = i64::try_from(delta) {
                self.reader.seek_relative(delta)?;
                self.position = offset;
                return Ok(offset);
            }
        }
        // 文件末尾、越界偏移等由底层流决定，失败时不更新位置。
        self.position = self.reader.seek(pos)?;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// 用读字节数做回归断言，避免以机器速度或文件缓存状态作为验收条件。
    #[test]
    fn central_directory_does_not_reread_a_buffer_per_entry() {
        use zip::write::SimpleFileOptions;

        struct Counted {
            cursor: Cursor<Vec<u8>>,
            bytes: usize,
        }
        impl Read for Counted {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let n = self.cursor.read(buf)?;
                self.bytes += n;
                Ok(n)
            }
        }
        impl Seek for Counted {
            fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
                self.cursor.seek(pos)
            }
        }

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for i in 0..512 {
            zip.start_file(format!("res/drawable/{i}.png"), options)
                .unwrap();
        }
        let mut cursor = zip.finish().unwrap();
        let len = cursor.get_ref().len();
        cursor.rewind().unwrap();
        let archive = crate::zip::open_buffered(Counted { cursor, bytes: 0 }).unwrap();
        assert_eq!(archive.len(), 512);
        // 两趟中央目录扫描，另留一倍文件大小给 EOCD 检测及预读。
        let read = archive.into_inner().reader.into_inner().bytes;
        assert!(read < 3 * len, "read {read} bytes for {len}-byte ZIP");
    }

    #[test]
    fn small_seeks_reuse_read_ahead() {
        let mut input = ZipBuffer::from_start(Cursor::new(b"abcdefgh"));
        let mut byte = [0];
        input.read_exact(&mut byte).unwrap();
        assert_eq!(input.seek(SeekFrom::Current(4)).unwrap(), 5);
        assert_eq!(input.reader.buffer(), b"fgh");
        assert_eq!(input.seek(SeekFrom::Start(2)).unwrap(), 2);
        assert_eq!(input.reader.buffer(), b"cdefgh");
        input.read_exact(&mut byte).unwrap();
        assert_eq!(byte, [b'c']);
        assert_eq!(input.stream_position().unwrap(), 3);
    }

    #[test]
    fn matches_cursor_across_boundaries_and_after_errors() {
        let data: Vec<_> = (0..25_000).map(|i| (i % 251) as u8).collect();
        let mut cursor = Cursor::new(data);
        let mut input = ZipBuffer::from_start(cursor.clone());
        for pos in [
            SeekFrom::Start(8190),
            SeekFrom::Current(-6),
            SeekFrom::Current(9000),
            SeekFrom::Start(0),
            SeekFrom::End(-3),
            SeekFrom::End(1),
            SeekFrom::Current(-50_000),
            SeekFrom::End(-25_000),
        ] {
            assert_eq!(input.seek(pos).ok(), cursor.seek(pos).ok());
            let mut actual = Vec::new();
            let mut expected = Vec::new();
            input.by_ref().take(6).read_to_end(&mut actual).unwrap();
            cursor.by_ref().take(6).read_to_end(&mut expected).unwrap();
            assert_eq!(actual, expected);
            assert_eq!(input.stream_position().unwrap(), cursor.position());
        }
    }
}
