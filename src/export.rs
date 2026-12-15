//! UTF-8 text export. The caller confirms overwrites and freezes the query
//! before invoking write. Nothing is published until the producer succeeds.
use anyhow::{Context, Result, ensure};
use csv::{Terminator, WriterBuilder};
use same_file::Handle;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::NamedTempFile;

/// Identity observed when the user picked the path, before any overwrite
/// prompt or queueing. Keep the original handle open to avoid inode reuse.
#[derive(Debug)]
pub struct Destination {
    path: PathBuf,
    selected: Option<Handle>,
    stop: Option<Arc<crate::engine::Cancel>>,
}

impl Destination {
    pub fn capture(path: &Path) -> Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            selected: identity(path)?,
            stop: None,
        })
    }

    pub fn with_cancel(mut self, stop: Arc<crate::engine::Cancel>) -> Self {
        self.stop = Some(stop);
        self
    }

    fn check_cancel(&self) -> Result<()> {
        ensure!(
            !self.stop.as_ref().is_some_and(|flag| flag.is_cancelled()),
            tr!("中止", "Cancelled", "已取消", "취소됨")
        );
        Ok(())
    }

    pub fn exists(&self) -> bool {
        self.selected.is_some()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn validate(&self, originals: &[PathBuf]) -> Result<()> {
        ensure!(
            !originals.contains(&self.path),
            tr!(
                "原本への上書きはできません。",
                "Cannot overwrite the source file.",
                "无法覆盖源文件。",
                "원본 파일을 덮어쓸 수 없습니다."
            )
        );
        let current = identity(&self.path)?;
        ensure!(
            current == self.selected,
            tr!(
                "選択後に出力先が変更されました。保存先を選び直してください。",
                "The destination changed after you selected it. Choose the destination again.",
                "导出目标在选定后已更改。请重新选择保存位置。",
                "선택한 후에 내보내기 대상이 변경되었습니다. 저장 위치를 다시 선택하세요."
            )
        );
        if let Some(output) = current {
            for source in originals {
                let original = Handle::from_path(source).context(tr!(
                    "原本との同一性を確認できません。",
                    "Could not verify whether the destination is the source file.",
                    "无法确认目标文件与源文件是否为同一文件。",
                    "대상 파일과 원본 파일이 동일한지 확인할 수 없습니다."
                ))?;
                ensure!(
                    output != original,
                    tr!(
                        "原本への上書きはできません。",
                        "Cannot overwrite the source file.",
                        "无法覆盖源文件。",
                        "원본 파일을 덮어쓸 수 없습니다."
                    )
                );
            }
        }
        Ok(())
    }
}

fn identity(dst: &Path) -> Result<Option<Handle>> {
    let meta = match fs::symlink_metadata(dst) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(e).context(tr!(
                "出力先を確認できません。",
                "Could not verify the export destination.",
                "无法确认导出目标。",
                "내보내기 대상을 확인할 수 없습니다."
            ));
        }
    };
    ensure!(
        meta.is_file() || meta.is_symlink(),
        tr!(
            "出力先に通常のファイルを指定してください。",
            "Select a regular file as the export destination.",
            "请选择普通文件作为导出目标。",
            "일반 파일을 내보내기 대상으로 선택하세요."
        )
    );
    let output = Handle::from_path(dst).context(tr!(
        "出力先を開けません。",
        "Could not open the destination file.",
        "无法打开目标文件。",
        "대상 파일을 열 수 없습니다."
    ))?;
    Ok(Some(output))
}

fn discard(file: NamedTempFile, error: anyhow::Error) -> anyhow::Error {
    let path = file.path().to_owned();
    match file.close() {
        Ok(()) => error,
        Err(e) => error.context(trf!(
            "一時ファイルを削除できませんでした（{e}）。使用中のアプリを閉じて削除してください。{}",
            "Could not remove the temporary file ({e}). Close any apps using it, then delete {}.",
            "无法删除临时文件（{e}）。请关闭正在使用该文件的应用，然后删除 {}。",
            "임시 파일을 삭제하지 못했습니다({e}). 사용 중인 앱을 닫은 후 다음 파일을 삭제하세요. {}",
            path.display()
        )),
    }
}

pub fn write(
    dst: &mut Destination,
    originals: &[PathBuf],
    names: &[String],
    delimiter: u8,
    bom: bool,
    header: bool,
    produce: impl FnOnce(&mut dyn FnMut(&[Option<String>]) -> Result<()>) -> Result<()>,
) -> Result<u64> {
    ensure!(
        !names.is_empty(),
        tr!(
            "出力する列を選んでください。",
            "Select columns to export.",
            "请选择要导出的列。",
            "내보낼 열을 선택하세요."
        )
    );
    ensure!(
        matches!(delimiter, b',' | b'\t'),
        tr!(
            "CSVまたはTSVを指定してください。",
            "Choose CSV or TSV.",
            "请选择 CSV 或 TSV。",
            "CSV 또는 TSV를 선택하세요."
        )
    );
    dst.check_cancel()?;
    dst.validate(originals)?;
    let directory = dst
        .path()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = NamedTempFile::new_in(directory).context(tr!(
        "保存先に一時ファイルを作成できません。",
        "Could not create a temporary file in the destination folder.",
        "无法在目标文件夹中创建临时文件。",
        "대상 폴더에 임시 파일을 만들 수 없습니다."
    ))?;
    let encode = (|| -> Result<u64> {
        if bom {
            temp.write_all(b"\xef\xbb\xbf")?;
        }
        let mut csv = WriterBuilder::new()
            .delimiter(delimiter)
            .terminator(Terminator::CRLF)
            .from_writer(temp.as_file_mut());
        if header {
            csv.write_record(names)?;
        }
        let mut rows = 0_u64;
        let mut failed = false;
        produce(&mut |row| {
            ensure!(
                !failed,
                tr!(
                    "出力は既に失敗しています。",
                    "The export has already failed.",
                    "导出已失败。",
                    "내보내기가 이미 실패했습니다."
                )
            );
            failed = true;
            ensure!(
                row.len() == names.len(),
                trf!(
                    "{}件目の列数が一致しません。",
                    "Column count mismatch in record {}.",
                    "第 {} 条记录的列数不符。",
                    "{}번째 레코드의 열 수가 일치하지 않습니다.",
                    rows + 1
                )
            );
            csv.write_record(row.iter().map(|v| v.as_deref().unwrap_or_default()))?;
            rows += 1;
            failed = false;
            Ok(())
        })?;
        // A producer must not turn a failed row write into a successful export.
        ensure!(
            !failed,
            tr!(
                "行の書き込みに失敗しました。",
                "Could not write the row.",
                "无法写入行数据。",
                "행을 쓰지 못했습니다."
            )
        );
        csv.flush().context(tr!(
            "出力を完了できません。保存先の空き容量を確認してください。",
            "Could not finish the export. Check the available disk space.",
            "无法完成导出。请检查目标位置的可用空间。",
            "내보내기를 완료하지 못했습니다. 저장 위치의 여유 공간을 확인하세요."
        ))?;
        drop(csv);
        temp.as_file().sync_all().context(tr!(
            "出力ファイルをディスクに保存できません。",
            "Could not save the exported file to disk.",
            "无法将导出文件保存到磁盘。",
            "내보낸 파일을 디스크에 저장할 수 없습니다."
        ))?;
        dst.validate(originals)?;
        Ok(rows)
    })();

    let rows = match encode {
        Ok(n) => n,
        Err(e) => return Err(discard(temp, e)),
    };
    if dst.stop.as_ref().is_some_and(|state| !state.begin_commit()) {
        return Err(discard(
            temp,
            anyhow::anyhow!(tr!("中止", "Cancelled", "已取消", "취소됨")),
        ));
    }
    // Windows cannot atomically replace some files while a destination
    // handle is open. Release it only after both identity checks.
    let committed = if dst.selected.take().is_some() {
        temp.persist(dst.path())
    } else {
        temp.persist_noclobber(dst.path())
    };
    if let Err(e) = committed {
        return Err(discard(e.file, e.error.into())).context(tr!(
            "出力ファイルを確定できません。",
            "Could not finalize the exported file.",
            "无法完成导出文件的保存。",
            "내보낸 파일의 저장을 완료할 수 없습니다."
        ));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn csv_roundtrip_text() -> Result<()> {
        let dir = tempdir()?;
        let dst = dir.path().join("結果.csv");
        let count = write(
            &mut Destination::capture(&dst)?,
            &[],
            &["A".into(), "B".into()],
            b',',
            true,
            true,
            |push| {
                push(&[Some("00123".into()), Some("a,\"b\"\n漢字".into())])?;
                push(&[None, Some("".into())])
            },
        )?;
        assert_eq!(count, 2);
        assert_eq!(
            fs::read_to_string(dst)?,
            "\u{feff}A,B\r\n00123,\"a,\"\"b\"\"\n漢字\"\r\n,\r\n"
        );
        Ok(())
    }

    #[test]
    fn tsv_single_empty_field_and_confirmed_replace() -> Result<()> {
        let dir = tempdir()?;
        let dst = dir.path().join("output.tsv");
        fs::write(&dst, "old")?;
        write(
            &mut Destination::capture(&dst)?,
            &[],
            &["A".into()],
            b'\t',
            false,
            false,
            |push| {
                push(&[Some("a\tb".into())])?;
                push(&[None])
            },
        )?;
        assert_eq!(fs::read(dst)?, b"\"a\tb\"\r\n\"\"\r\n");
        Ok(())
    }

    #[test]
    fn reject_original_and_hard_link() -> Result<()> {
        let dir = tempdir()?;
        let src = dir.path().join("input.csv");
        fs::write(&src, "source")?;
        let alias = dir.path().join("alias.csv");
        fs::hard_link(&src, &alias)?;
        for dst in [&src, &alias] {
            assert!(
                write(
                    &mut Destination::capture(dst)?,
                    std::slice::from_ref(&src),
                    &["A".into()],
                    b',',
                    false,
                    false,
                    |_| Ok(())
                )
                .is_err()
            );
            assert_eq!(fs::read(dst)?, b"source");
        }
        Ok(())
    }

    #[test]
    fn cancellation_or_invalid_record_preserves_old_output() -> Result<()> {
        let dir = tempdir()?;
        let dst = dir.path().join("out.csv");
        fs::write(&dst, "previous")?;
        let names = ["k".to_string()];
        let stopped = write(
            &mut Destination::capture(&dst)?,
            &[],
            &names,
            b',',
            true,
            true,
            |push| {
                push(&[Some("x".into())])?;
                anyhow::bail!("中止")
            },
        );
        assert_eq!(stopped.unwrap_err().to_string(), "中止");
        let malformed = write(
            &mut Destination::capture(&dst)?,
            &[],
            &names,
            b',',
            false,
            false,
            |push| {
                let _ = push(&[None, None]);
                Ok(())
            },
        );
        assert!(malformed.is_err());
        assert_eq!(fs::read(dst)?, b"previous");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn do_not_replace_newly_created_file() -> Result<()> {
        let dir = tempdir()?;
        let dst = dir.path().join("other.csv");
        let result = write(
            &mut Destination::capture(&dst)?,
            &[],
            &["A".into()],
            b',',
            false,
            true,
            |_| {
                fs::write(&dst, "other")?;
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(dst)?, b"other");
        Ok(())
    }

    #[test]
    fn queued_export_rejects_new_file_before_production() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("queued.csv");
        let mut dst = Destination::capture(&path)?;
        assert!(!dst.exists());
        assert_eq!(dst.path(), path);
        fs::write(&path, "created after selection")?;
        let result = write(&mut dst, &[], &["A".into()], b',', false, true, |_| {
            panic!("the export should not start after a destination change");
        });
        assert!(result.is_err());
        assert_eq!(fs::read(path)?, b"created after selection");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn queued_export_rejects_replaced_or_removed_file() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("confirmed.csv");
        fs::write(&path, "confirmed")?;
        let mut dst = Destination::capture(&path)?;
        assert!(dst.exists());
        let mut attempt = || {
            write(&mut dst, &[], &["A".into()], b',', false, true, |_| {
                panic!("the export should not start after a destination change");
            })
        };
        let backup = dir.path().join("moved.csv");
        fs::rename(&path, &backup)?;
        assert!(attempt().is_err());
        assert!(!path.exists());
        fs::write(&path, "other")?;
        assert!(attempt().is_err());
        assert_eq!(fs::read(path)?, b"other");
        assert_eq!(fs::read(backup)?, b"confirmed");
        Ok(())
    }

    #[test]
    fn do_not_replace_changed_destination_during_export() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("confirmed.csv");
        let backup = dir.path().join("moved.csv");
        fs::write(&path, "confirmed")?;
        let mut dst = Destination::capture(&path)?;
        let result = write(&mut dst, &[], &["A".into()], b',', false, true, |push| {
            push(&[Some("abc".into())])?;
            fs::rename(&path, &backup)?;
            fs::write(&path, "other")?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(path)?, b"other");
        assert_eq!(fs::read(backup)?, b"confirmed");
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn cancellation_after_last_row_skips_commit() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("cancel.csv");
        let flag = Arc::new(crate::engine::Cancel::default());
        fs::write(&path, "original")?;
        let mut dst = Destination::capture(&path)?.with_cancel(flag.clone());
        let result = write(&mut dst, &[], &["A".into()], b',', false, true, |push| {
            push(&[Some("last row".into())])?;
            flag.request();
            Ok(())
        });
        assert_eq!(result.unwrap_err().to_string(), "中止");
        assert_eq!(fs::read(path)?, b"original");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }
}
