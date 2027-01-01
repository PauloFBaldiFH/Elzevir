// SPDX-License-Identifier: GPL-3.0-or-later
//! `WebDAV` accepts one buffer per PUT. A versioned length record commits an
//! ordered set of bounded objects after their combined read-back hash matches.
use super::{
    CORRUPT, File, LIMIT, MISSING, Operator, PART, Read, Sha256, Write, bounded, check_hash,
    damaged, put, read_back, read_object, write_missing,
};
use sha2::Digest as _;

pub(super) fn stage(
    mut source: File,
    mut output: impl Write,
    limit: u64,
    control: &crate::cancellation::Control,
) -> Result<String, String> {
    let size = source
        .metadata()
        .map_err(|_| "Cannot inspect the selected file.")?
        .len();
    if size > limit {
        return Err(super::UPLOAD_LIMIT.into());
    }
    let mut buffer = vec![0; 65536];
    let mut total = 0;
    let mut sum = Sha256::new();
    loop {
        crate::cancellation::check(control)?;
        let n = source
            .read(&mut buffer)
            .map_err(|_| "Cannot read the selected file.")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Err("The selected file changed during preparation.".into());
        }
        let block = buffer.get(..n).ok_or("Invalid file read length.")?;
        output
            .write_all(block)
            .map_err(|_| "Cannot stage the selected file. Check free space.")?;
        sum.update(block);
    }
    if total != size {
        return Err("The selected file changed during preparation.".into());
    }
    Ok(format!("{:x}", sum.finalize()))
}

fn part_size(size: u64, index: u64) -> u64 {
    (size - index * PART).min(PART)
}

async fn read_size(op: &Operator, marker: &str) -> Result<u64, String> {
    let mut bytes = Vec::new();
    read_object(op, marker, 10, &mut bytes, &mut Sha256::new()).await?;
    let size = std::str::from_utf8(&bytes)
        .map_err(|_| CORRUPT)?
        .parse::<u64>()
        .map_err(|_| CORRUPT)?;
    if size <= PART || size > LIMIT || size.to_string().as_bytes() != bytes {
        return Err(CORRUPT.into());
    }
    Ok(size)
}

pub(super) async fn put_file(op: &Operator, mut file: File, digest: &str) -> Result<(), String> {
    let size = file
        .metadata()
        .map_err(|_| "Cannot inspect the staged file.")?
        .len();
    if size <= PART {
        return put(op, bounded(file)?, digest).await;
    }
    if size > LIMIT {
        return Err("The file exceeds the WebDAV size limit.".into());
    }
    // Recovery reads a single object first. A conflicting one would hide this set.
    if op.exists(digest).await.map_err(|e| super::failure(&e))? {
        return Err(damaged(digest));
    }
    let mut sum = Sha256::new();
    for index in 0..size.div_ceil(PART) {
        let key = format!("{digest}.v1.{index}");
        let length = part_size(size, index);
        let mut data = vec![0; usize::try_from(length).map_err(|_| CORRUPT)?];
        file.read_exact(&mut data)
            .map_err(|_| "Cannot read the staged file.")?;
        sum.update(&data);
        let sent = Sha256::digest(&data);
        write_missing(op, &key, data).await?;
        let mut stored = Sha256::new();
        read_back(op, &key, length, &mut stored).await?;
        if stored.finalize() != sent {
            return Err(damaged(&key));
        }
    }
    check_hash(sum, digest)?;
    let marker = format!("{digest}.parts-v1");
    write_missing(op, &marker, size.to_string().into_bytes()).await?;
    match read_size(op, &marker).await {
        Ok(stored) if stored == size => Ok(()),
        Err(error) if error == MISSING => Err(super::UNCONFIRMED.into()),
        Err(error) if error != CORRUPT => Err(error),
        Ok(_) | Err(_) => Err(damaged(&marker)),
    }
}

pub(super) async fn download(
    op: &Operator,
    digest: &str,
    output: &mut File,
    mut available: impl FnMut() -> Result<Option<u64>, String>,
) -> Result<(), String> {
    let mut sum = Sha256::new();
    match read_object(op, digest, PART, &mut *output, &mut sum).await {
        Ok(_) => return check_hash(sum, digest),
        Err(error) if error == MISSING => (),
        Err(error) => return Err(error),
    }
    let size = read_size(op, &format!("{digest}.parts-v1")).await?;
    // Windows keeps the transfer while writing a full publication copy.
    // Bytes already staged are already reflected in the free-space reading.
    let reserve = if cfg!(windows) { size } else { 0 };
    for index in 0..size.div_ceil(PART) {
        let remaining = size - index * PART;
        if available()?.is_some_and(|free| free < remaining + reserve) {
            return Err(super::FOLDER_FULL.into());
        }
        let key = format!("{digest}.v1.{index}");
        let length = part_size(size, index);
        if read_object(op, &key, length, &mut *output, &mut sum).await? != length {
            return Err(CORRUPT.into());
        }
    }
    check_hash(sum, digest)
}
