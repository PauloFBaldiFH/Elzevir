// SPDX-License-Identifier: GPL-3.0-or-later
//! A small fictional base of ISIS: its `.mst` and its `.xrf`.

/// A base whose records have `fields`, numbered from 1.
pub(crate) fn base(records: &[&[(i16, &[u8])]]) -> (Vec<u8>, Vec<u8>) {
    let next = i32::try_from(records.len() + 1).unwrap();
    let mut mst = [0_i32.to_le_bytes(), next.to_le_bytes()].concat();
    mst.resize(64, 0);
    let mut xrf = (-1_i32).to_le_bytes().to_vec();
    for (mfn, fields) in (1_i32..).zip(records) {
        // No record starts in the last bytes of a block.
        if mst.len() % 512 > 498 {
            mst.resize(mst.len().next_multiple_of(512), 0);
        }
        let place = (mst.len() / 512 + 1) * 2048 + mst.len() % 512;
        xrf.extend(i32::try_from(place).unwrap().to_le_bytes());
        let mut directory = Vec::new();
        let mut data: Vec<u8> = Vec::new();
        for (tag, field) in *fields {
            directory.extend(tag.to_le_bytes());
            for number in [data.len(), field.len()] {
                directory.extend(i16::try_from(number).unwrap().to_le_bytes());
            }
            data.extend(*field);
        }
        let start = 18 + directory.len();
        data.resize((start + data.len()).next_multiple_of(2) - start, 0);
        mst.extend(mfn.to_le_bytes());
        for number in [start + data.len(), 0, 0, 0, start, fields.len(), 0] {
            mst.extend(i16::try_from(number).unwrap().to_le_bytes());
        }
        mst.extend(directory);
        mst.extend(data);
    }
    mst.resize(mst.len().next_multiple_of(512), 0);
    xrf.resize(512, 0);
    (mst, xrf)
}
