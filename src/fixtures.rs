#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecFixtureKind {
    Hdr10,
    Hlg,
    DolbyVision,
    DolbyDigital,
    DolbyAtmos,
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}

fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    assert_eq!(
        rgba.len(),
        width as usize * height as usize * 4,
        "rgba buffer length must equal width * height * 4"
    );

    let row_bytes = width as usize * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0); // filter type 0 (None)
        raw.extend_from_slice(row);
    }

    // Zlib stream using uncompressed DEFLATE stored blocks.
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78);
    zlib.push(0x01);
    let chunks = raw.chunks(65535);
    let total_chunks = chunks.len().max(1);
    if raw.is_empty() {
        zlib.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
    } else {
        for (idx, chunk) in raw.chunks(65535).enumerate() {
            let is_final = idx + 1 == total_chunks;
            zlib.push(if is_final { 0x01 } else { 0x00 });
            let len = chunk.len() as u16;
            zlib.extend_from_slice(&len.to_le_bytes());
            zlib.extend_from_slice(&(!len).to_le_bytes());
            zlib.extend_from_slice(chunk);
        }
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_png_chunk(&mut out, b"IHDR", &ihdr);
    push_png_chunk(&mut out, b"IDAT", &zlib);
    push_png_chunk(&mut out, b"IEND", &[]);
    out
}

struct BitWriter {
    bytes: Vec<u8>,
    cur: u8,
    bits_in_cur: u8,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            cur: 0,
            bits_in_cur: 0,
        }
    }

    fn write_bit(&mut self, bit: u8) {
        self.cur = (self.cur << 1) | (bit & 1);
        self.bits_in_cur += 1;
        if self.bits_in_cur == 8 {
            self.bytes.push(self.cur);
            self.cur = 0;
            self.bits_in_cur = 0;
        }
    }

    fn write_bits(&mut self, val: u32, count: u8) {
        for i in (0..count).rev() {
            self.write_bit(((val >> i) & 1) as u8);
        }
    }

    fn write_ue(&mut self, val: u32) {
        let code = val + 1;
        let bits = 32 - code.leading_zeros();
        for _ in 0..(bits - 1) {
            self.write_bit(0);
        }
        self.write_bits(code, bits as u8);
    }

    fn write_se(&mut self, val: i32) {
        let mapped = if val <= 0 {
            (-2 * val) as u32
        } else {
            (2 * val - 1) as u32
        };
        self.write_ue(mapped);
    }

    fn align_zero(&mut self) {
        while self.bits_in_cur != 0 {
            self.write_bit(0);
        }
    }

    fn write_byte_aligned(&mut self, b: u8) {
        debug_assert_eq!(self.bits_in_cur, 0);
        self.bytes.push(b);
    }

    fn rbsp_trailing_bits(&mut self) {
        self.write_bit(1);
        self.align_zero();
    }

    fn into_nalu(self, nal_header: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes.len() + 8);
        out.push(nal_header);
        let mut zeros = 0u8;
        for b in self.bytes {
            if zeros >= 2 && b <= 0x03 {
                out.push(0x03);
                zeros = 0;
            }
            out.push(b);
            if b == 0 {
                zeros = zeros.saturating_add(1);
            } else {
                zeros = 0;
            }
        }
        out
    }
}

fn build_sps_nalu(width: u16, height: u16) -> Vec<u8> {
    let mb_w = (width as u32).div_ceil(16);
    let mb_h = (height as u32).div_ceil(16);
    let crop_right = (mb_w * 16 - width as u32) / 2;
    let crop_bottom = (mb_h * 16 - height as u32) / 2;
    let needs_crop = crop_right > 0 || crop_bottom > 0;

    let mut bw = BitWriter::new();
    bw.write_bits(66, 8); // Constrained Baseline profile_idc
    bw.write_bits(0xC0, 8); // constraint_set0_flag=1, constraint_set1_flag=1
    bw.write_bits(30, 8); // level_idc = 3.0
    bw.write_ue(0); // seq_parameter_set_id
    bw.write_ue(0); // log2_max_frame_num_minus4
    bw.write_ue(0); // pic_order_cnt_type
    bw.write_ue(0); // log2_max_pic_order_cnt_lsb_minus4
    bw.write_ue(0); // max_num_ref_frames
    bw.write_bit(0); // gaps_in_frame_num_value_allowed_flag
    bw.write_ue(mb_w - 1);
    bw.write_ue(mb_h - 1);
    bw.write_bit(1); // frame_mbs_only_flag
    bw.write_bit(0); // direct_8x8_inference_flag
    if needs_crop {
        bw.write_bit(1);
        bw.write_ue(0);
        bw.write_ue(crop_right);
        bw.write_ue(0);
        bw.write_ue(crop_bottom);
    } else {
        bw.write_bit(0);
    }
    bw.write_bit(0); // vui_parameters_present_flag
    bw.rbsp_trailing_bits();
    bw.into_nalu(0x67)
}

fn build_pps_nalu() -> Vec<u8> {
    let mut bw = BitWriter::new();
    bw.write_ue(0); // pic_parameter_set_id
    bw.write_ue(0); // seq_parameter_set_id
    bw.write_bit(0); // entropy_coding_mode_flag (CAVLC)
    bw.write_bit(0); // bottom_field_pic_order_in_frame_present_flag
    bw.write_ue(0); // num_slice_groups_minus1
    bw.write_ue(0); // num_ref_idx_l0_default_active_minus1
    bw.write_ue(0); // num_ref_idx_l1_default_active_minus1
    bw.write_bit(0); // weighted_pred_flag
    bw.write_bits(0, 2); // weighted_bipred_idc
    bw.write_se(0); // pic_init_qp_minus26
    bw.write_se(0); // pic_init_qs_minus26
    bw.write_se(0); // chroma_qp_index_offset
    bw.write_bit(0); // deblocking_filter_control_present_flag
    bw.write_bit(0); // constrained_intra_pred_flag
    bw.write_bit(0); // redundant_pic_cnt_present_flag
    bw.rbsp_trailing_bits();
    bw.into_nalu(0x68)
}

fn build_idr_pcm_nalu(mb_w: usize, mb_h: usize, frame_idx: u32) -> Vec<u8> {
    let mut bw = BitWriter::new();
    bw.write_ue(0); // first_mb_in_slice
    bw.write_ue(7); // slice_type = I (all I)
    bw.write_ue(0); // pic_parameter_set_id
    bw.write_bits(0, 4); // frame_num
    bw.write_ue(frame_idx % 2); // alternating idr_pic_id
    bw.write_bits(0, 4); // pic_order_cnt_lsb
    bw.write_bit(0); // no_output_of_prior_pics_flag
    bw.write_bit(0); // long_term_reference_flag
    bw.write_se(0); // slice_qp_delta

    let shift = frame_idx as usize * 3;
    for mby in 0..mb_h {
        for mbx in 0..mb_w {
            bw.write_ue(25); // I_PCM
            bw.align_zero();

            // 16x16 luma block with moving non-uniform bands
            for py in 0..16usize {
                for px in 0..16usize {
                    let gx = mbx * 16 + px;
                    let gy = mby * 16 + py;
                    let band = ((gx + shift * 2) / 16 + gy / 16) % 4;
                    let y_val = 40 + (band as u8) * 48;
                    bw.write_byte_aligned(y_val);
                }
            }
            // 8x8 Cb block
            for cy in 0..8usize {
                for cx in 0..8usize {
                    let gx = mbx * 8 + cx;
                    let gy = mby * 8 + cy;
                    let cb = 64 + (((gx + shift) / 8) % 4) as u8 * 40 + ((gy % 2) as u8) * 8;
                    bw.write_byte_aligned(cb);
                }
            }
            // 8x8 Cr block
            for cy in 0..8usize {
                for cx in 0..8usize {
                    let gx = mbx * 8 + cx;
                    let gy = mby * 8 + cy;
                    let cr = 200 - (((gy + shift) / 8) % 4) as u8 * 40 - ((gx % 2) as u8) * 8;
                    bw.write_byte_aligned(cr);
                }
            }
        }
    }

    bw.rbsp_trailing_bits();
    bw.into_nalu(0x65)
}

fn mp4_box(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let total = 8 + payload.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(total as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    out
}

fn mp4_full_box(tag: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + payload.len());
    body.push(version);
    body.extend_from_slice(&flags.to_be_bytes()[1..4]);
    body.extend_from_slice(payload);
    mp4_box(tag, &body)
}

fn identity_matrix() -> [u8; 36] {
    let mut m = [0u8; 36];
    m[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    m[16..20].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    m[32..36].copy_from_slice(&0x4000_0000u32.to_be_bytes());
    m
}

fn build_mvhd(timescale: u32, duration: u32, next_track_id: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(96);
    p.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    p.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    p.extend_from_slice(&timescale.to_be_bytes());
    p.extend_from_slice(&duration.to_be_bytes());
    p.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    p.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    p.extend_from_slice(&[0u8; 10]); // reserved
    p.extend_from_slice(&identity_matrix());
    p.extend_from_slice(&[0u8; 24]); // pre_defined
    p.extend_from_slice(&next_track_id.to_be_bytes());
    mp4_full_box(b"mvhd", 0, 0, &p)
}

fn build_tkhd(track_id: u32, duration: u32, volume: u16, width: u16, height: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(80);
    p.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    p.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    p.extend_from_slice(&track_id.to_be_bytes());
    p.extend_from_slice(&0u32.to_be_bytes()); // reserved
    p.extend_from_slice(&duration.to_be_bytes());
    p.extend_from_slice(&[0u8; 8]); // reserved
    p.extend_from_slice(&0i16.to_be_bytes()); // layer
    p.extend_from_slice(&0i16.to_be_bytes()); // alternate_group
    p.extend_from_slice(&volume.to_be_bytes());
    p.extend_from_slice(&0u16.to_be_bytes()); // reserved
    p.extend_from_slice(&identity_matrix());
    p.extend_from_slice(&((width as u32) << 16).to_be_bytes());
    p.extend_from_slice(&((height as u32) << 16).to_be_bytes());
    mp4_full_box(b"tkhd", 0, 3, &p)
}

fn build_mdhd(timescale: u32, duration: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(20);
    p.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    p.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    p.extend_from_slice(&timescale.to_be_bytes());
    p.extend_from_slice(&duration.to_be_bytes());
    p.extend_from_slice(&0x55C4u16.to_be_bytes()); // language "und"
    p.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    mp4_full_box(b"mdhd", 0, 0, &p)
}

fn build_hdlr(handler_type: &[u8; 4], name: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(20 + name.len());
    p.extend_from_slice(&0u32.to_be_bytes()); // pre_defined
    p.extend_from_slice(handler_type);
    p.extend_from_slice(&[0u8; 12]); // reserved
    p.extend_from_slice(name);
    mp4_full_box(b"hdlr", 0, 0, &p)
}

fn build_dinf() -> Vec<u8> {
    let url = mp4_full_box(b"url ", 0, 1, &[]);
    let mut dref_p = Vec::with_capacity(4 + url.len());
    dref_p.extend_from_slice(&1u32.to_be_bytes());
    dref_p.extend_from_slice(&url);
    let dref = mp4_full_box(b"dref", 0, 0, &dref_p);
    mp4_box(b"dinf", &dref)
}

fn build_video_sample_entry(tag: &[u8; 4], width: u16, height: u16, child_boxes: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(78 + child_boxes.len());
    p.extend_from_slice(&[0u8; 6]); // reserved
    p.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    p.extend_from_slice(&[0u8; 16]); // pre_defined + reserved
    p.extend_from_slice(&width.to_be_bytes());
    p.extend_from_slice(&height.to_be_bytes());
    p.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // horizresolution 72 dpi
    p.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // vertresolution 72 dpi
    p.extend_from_slice(&0u32.to_be_bytes()); // reserved
    p.extend_from_slice(&1u16.to_be_bytes()); // frame_count
    p.extend_from_slice(&[0u8; 32]); // compressorname
    p.extend_from_slice(&0x0018u16.to_be_bytes()); // depth 24
    p.extend_from_slice(&(-1i16).to_be_bytes()); // pre_defined
    p.extend_from_slice(child_boxes);
    mp4_box(tag, &p)
}

fn build_audio_sample_entry(
    tag: &[u8; 4],
    channels: u16,
    sample_rate: u32,
    child_boxes: &[u8],
) -> Vec<u8> {
    let mut p = Vec::with_capacity(28 + child_boxes.len());
    p.extend_from_slice(&[0u8; 6]); // reserved
    p.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    p.extend_from_slice(&[0u8; 8]); // reserved
    p.extend_from_slice(&channels.to_be_bytes());
    p.extend_from_slice(&16u16.to_be_bytes()); // samplesize
    p.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    p.extend_from_slice(&0u16.to_be_bytes()); // reserved
    p.extend_from_slice(&(sample_rate << 16).to_be_bytes());
    p.extend_from_slice(child_boxes);
    mp4_box(tag, &p)
}

fn build_stsd(entry: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(4 + entry.len());
    p.extend_from_slice(&1u32.to_be_bytes());
    p.extend_from_slice(entry);
    mp4_full_box(b"stsd", 0, 0, &p)
}

fn build_stts(sample_count: u32, sample_delta: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(12);
    p.extend_from_slice(&1u32.to_be_bytes());
    p.extend_from_slice(&sample_count.to_be_bytes());
    p.extend_from_slice(&sample_delta.to_be_bytes());
    mp4_full_box(b"stts", 0, 0, &p)
}

fn build_stsc(samples_per_chunk: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(16);
    p.extend_from_slice(&1u32.to_be_bytes());
    p.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
    p.extend_from_slice(&samples_per_chunk.to_be_bytes());
    p.extend_from_slice(&1u32.to_be_bytes()); // sample_description_index
    mp4_full_box(b"stsc", 0, 0, &p)
}

fn build_stss(count: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(4 + count as usize * 4);
    p.extend_from_slice(&count.to_be_bytes());
    for i in 1..=count {
        p.extend_from_slice(&i.to_be_bytes());
    }
    mp4_full_box(b"stss", 0, 0, &p)
}

fn build_stsz(constant_size: u32, sample_count: u32, sizes: &[u32]) -> Vec<u8> {
    let mut p = Vec::with_capacity(8 + sizes.len() * 4);
    p.extend_from_slice(&constant_size.to_be_bytes());
    p.extend_from_slice(&sample_count.to_be_bytes());
    for &sz in sizes {
        p.extend_from_slice(&sz.to_be_bytes());
    }
    mp4_full_box(b"stsz", 0, 0, &p)
}

fn build_stco(chunk_offset: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(8);
    p.extend_from_slice(&1u32.to_be_bytes());
    p.extend_from_slice(&chunk_offset.to_be_bytes());
    mp4_full_box(b"stco", 0, 0, &p)
}

fn build_ftyp(brands: &[&[u8; 4]]) -> Vec<u8> {
    let mut p = Vec::with_capacity(8 + brands.len() * 4);
    p.extend_from_slice(brands[0]);
    p.extend_from_slice(&0x0000_0200u32.to_be_bytes());
    for b in brands {
        p.extend_from_slice(*b);
    }
    mp4_box(b"ftyp", &p)
}

fn build_esds_aac_lc() -> Vec<u8> {
    // ES_Descriptor for AAC-LC 48kHz mono (AudioSpecificConfig = 0x11 0x88)
    let p = [
        0x03, 25, // ES_Descriptor tag + len
        0x00, 0x02, 0x00, // ES_ID=2, flags=0
        0x04, 17, // DecoderConfigDescriptor tag + len
        0x40, // objectTypeIndication: Audio ISO/IEC 14496-3
        0x15, // streamType=5 (audio), upStream=0, reserved=1
        0x00, 0x00, 0x00, // bufferSizeDB
        0x00, 0x00, 0xFA, 0x00, // maxBitrate 64000
        0x00, 0x00, 0xFA, 0x00, // avgBitrate 64000
        0x05, 2, // DecoderSpecificInfo tag + len
        0x11, 0x88, // AAC-LC 48kHz 1ch
        0x06, 1, 0x02, // SLConfigDescriptor
    ];
    mp4_full_box(b"esds", 0, 0, &p)
}

pub fn generate_playable_h264_mp4(width: u16, height: u16, frames: u32, fps: u32) -> Vec<u8> {
    let width = width.max(16);
    let height = height.max(16);
    let frames = frames.max(1);
    let fps = fps.max(1);

    let mb_w = (width as usize).div_ceil(16);
    let mb_h = (height as usize).div_ceil(16);
    let sps = build_sps_nalu(width, height);
    let pps = build_pps_nalu();

    let mut avcc_p = Vec::with_capacity(16 + sps.len() + pps.len());
    avcc_p.extend_from_slice(&[1, 66, 0xC0, 30, 0xFF, 0xE1]);
    avcc_p.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    avcc_p.extend_from_slice(&sps);
    avcc_p.push(1);
    avcc_p.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    avcc_p.extend_from_slice(&pps);
    let avcc = mp4_box(b"avcC", &avcc_p);

    let mut video_mdat = Vec::new();
    let mut video_sizes = Vec::with_capacity(frames as usize);
    for idx in 0..frames {
        let nalu = build_idr_pcm_nalu(mb_w, mb_h, idx);
        let sample_len = (4 + nalu.len()) as u32;
        video_sizes.push(sample_len);
        video_mdat.extend_from_slice(&(nalu.len() as u32).to_be_bytes());
        video_mdat.extend_from_slice(&nalu);
    }

    // Minimal silent raw AAC-LC frame (48kHz, 1ch, 1024 samples): ID_SCE + max_sfb=0 + ID_END
    const SILENT_AAC_FRAME: [u8; 4] = [0x01, 0x00, 0x00, 0x07];
    let audio_frames = ((frames as u64 * 48_000) / fps as u64).div_ceil(1024).max(1) as u32;
    let mut audio_mdat = Vec::with_capacity(audio_frames as usize * SILENT_AAC_FRAME.len());
    for _ in 0..audio_frames {
        audio_mdat.extend_from_slice(&SILENT_AAC_FRAME);
    }

    let movie_duration_ms = ((frames as u64 * 1000) / fps as u64).max(1) as u32;
    let video_timescale = fps * 1000;
    let video_duration = frames * 1000;
    let audio_timescale = 48_000u32;
    let audio_duration = audio_frames * 1024;
    let audio_track_duration_ms = ((audio_duration as u64 * 1000) / audio_timescale as u64).max(1) as u32;

    let ftyp = build_ftyp(&[b"isom", b"iso2", b"avc1", b"mp41"]);

    let build_moov = |video_offset: u32, audio_offset: u32| -> Vec<u8> {
        let avc1 = build_video_sample_entry(b"avc1", width, height, &avcc);
        let v_stbl = mp4_box(
            b"stbl",
            &[
                build_stsd(&avc1),
                build_stts(frames, 1000),
                build_stss(frames),
                build_stsc(frames),
                build_stsz(0, frames, &video_sizes),
                build_stco(video_offset),
            ]
            .concat(),
        );
        let vmhd = mp4_full_box(b"vmhd", 0, 1, &[0u8; 8]);
        let v_minf = mp4_box(b"minf", &[vmhd, build_dinf(), v_stbl].concat());
        let v_mdia = mp4_box(
            b"mdia",
            &[
                build_mdhd(video_timescale, video_duration),
                build_hdlr(b"vide", b"VideoHandler\0"),
                v_minf,
            ]
            .concat(),
        );
        let v_trak = mp4_box(
            b"trak",
            &[build_tkhd(1, movie_duration_ms, 0, width, height), v_mdia].concat(),
        );

        let esds = build_esds_aac_lc();
        let mp4a = build_audio_sample_entry(b"mp4a", 1, audio_timescale, &esds);
        let a_stbl = mp4_box(
            b"stbl",
            &[
                build_stsd(&mp4a),
                build_stts(audio_frames, 1024),
                build_stsc(audio_frames),
                build_stsz(SILENT_AAC_FRAME.len() as u32, audio_frames, &[]),
                build_stco(audio_offset),
            ]
            .concat(),
        );
        let smhd = mp4_full_box(b"smhd", 0, 0, &[0u8; 4]);
        let a_minf = mp4_box(b"minf", &[smhd, build_dinf(), a_stbl].concat());
        let a_mdia = mp4_box(
            b"mdia",
            &[
                build_mdhd(audio_timescale, audio_duration),
                build_hdlr(b"soun", b"SoundHandler\0"),
                a_minf,
            ]
            .concat(),
        );
        let a_trak = mp4_box(
            b"trak",
            &[build_tkhd(2, audio_track_duration_ms, 0x0100, 0, 0), a_mdia].concat(),
        );

        mp4_box(
            b"moov",
            &[build_mvhd(1000, movie_duration_ms, 3), v_trak, a_trak].concat(),
        )
    };

    let moov_size = build_moov(0, 0).len();
    let video_offset = (ftyp.len() + moov_size + 8) as u32;
    let audio_offset = video_offset + video_mdat.len() as u32;
    let moov = build_moov(video_offset, audio_offset);
    let mdat = mp4_box(b"mdat", &[video_mdat, audio_mdat].concat());

    [ftyp, moov, mdat].concat()
}

fn build_hvcc_main10() -> Vec<u8> {
    // 23-byte HEVCDecoderConfigurationRecord (Main10)
    let p = [
        0x01,       // configurationVersion
        0x02,       // general_profile_space=0, tier=0, profile_idc=2 (Main10)
        0x20, 0x00, 0x00, 0x00, // general_profile_compatibility_flags
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // general_constraint_indicator_flags
        120,        // general_level_idc (4.0)
        0xF0, 0x00, // min_spatial_segmentation_idc
        0xFC,       // parallelismType
        0xFD,       // chromaFormat 4:2:0
        0xFA,       // bitDepthLumaMinus8 = 2 (10-bit)
        0xFA,       // bitDepthChromaMinus8 = 2 (10-bit)
        0x00, 0x00, // avgFrameRate
        0x0F,       // lengthSizeMinusOne = 3
        0x00,       // numOfArrays
    ];
    mp4_box(b"hvcC", &p)
}

fn build_colr_nclx(primaries: u16, transfer: u16, matrix: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(11);
    p.extend_from_slice(b"nclx");
    p.extend_from_slice(&primaries.to_be_bytes());
    p.extend_from_slice(&transfer.to_be_bytes());
    p.extend_from_slice(&matrix.to_be_bytes());
    p.push(0); // full_range_flag = 0
    mp4_box(b"colr", &p)
}

fn build_dvvc() -> Vec<u8> {
    // 24-byte DOVIDecoderConfigurationRecord: v1.0, profile 5, level 6, rpu=1, el=0, bl=1
    let mut p = [0u8; 24];
    p[0] = 1;
    p[1] = 0;
    p[2] = 0x0A;
    p[3] = 0x35;
    mp4_box(b"dvvC", &p)
}

pub fn generate_codec_probe_mp4(profile: CodecFixtureKind) -> Vec<u8> {
    let ftyp = match profile {
        CodecFixtureKind::DolbyVision => build_ftyp(&[b"mp42", b"isom", b"dvh1", b"mp41"]),
        CodecFixtureKind::Hdr10 | CodecFixtureKind::Hlg => build_ftyp(&[b"isom", b"iso2", b"hvc1", b"mp41"]),
        CodecFixtureKind::DolbyDigital | CodecFixtureKind::DolbyAtmos => build_ftyp(&[b"isom", b"iso2", b"mp41"]),
    };

    let sample = [0x00u8, 0x00, 0x00, 0x00];
    let is_video = matches!(
        profile,
        CodecFixtureKind::Hdr10 | CodecFixtureKind::Hlg | CodecFixtureKind::DolbyVision
    );

    let build_moov = |chunk_offset: u32| -> Vec<u8> {
        let (tkhd, mdhd, hdlr, media_hdr, stsd_entry, stss_opt) = if is_video {
            let (tag, extra) = match profile {
                CodecFixtureKind::Hdr10 => {
                    (b"hvc1", [build_hvcc_main10(), build_colr_nclx(9, 16, 9)].concat())
                }
                CodecFixtureKind::Hlg => {
                    (b"hvc1", [build_hvcc_main10(), build_colr_nclx(9, 18, 9)].concat())
                }
                CodecFixtureKind::DolbyVision => {
                    (b"dvh1", [build_hvcc_main10(), build_dvvc()].concat())
                }
                _ => unreachable!(),
            };
            (
                build_tkhd(1, 1000, 0, 1920, 1080),
                build_mdhd(90_000, 90_000),
                build_hdlr(b"vide", b"VideoHandler\0"),
                mp4_full_box(b"vmhd", 0, 1, &[0u8; 8]),
                build_video_sample_entry(tag, 1920, 1080, &extra),
                Some(build_stss(1)),
            )
        } else {
            let (tag, extra) = match profile {
                CodecFixtureKind::DolbyDigital => {
                    (b"ac-3", mp4_box(b"dac3", &[0x10, 0x3D, 0xE0]))
                }
                CodecFixtureKind::DolbyAtmos => (
                    b"ec-3",
                    mp4_box(b"dec3", &[0x18, 0x00, 0x20, 0x0F, 0x00, 0x01, 0x10]),
                ),
                _ => unreachable!(),
            };
            (
                build_tkhd(1, 1000, 0x0100, 0, 0),
                build_mdhd(48_000, 48_000),
                build_hdlr(b"soun", b"SoundHandler\0"),
                mp4_full_box(b"smhd", 0, 0, &[0u8; 4]),
                build_audio_sample_entry(tag, 6, 48_000, &extra),
                None,
            )
        };

        let sample_delta = if is_video { 90_000 } else { 48_000 };
        let mut stbl_children = vec![
            build_stsd(&stsd_entry),
            build_stts(1, sample_delta),
            build_stsc(1),
            build_stsz(sample.len() as u32, 1, &[]),
            build_stco(chunk_offset),
        ];
        if let Some(stss) = stss_opt {
            stbl_children.insert(2, stss);
        }
        let stbl = mp4_box(b"stbl", &stbl_children.concat());
        let minf = mp4_box(b"minf", &[media_hdr, build_dinf(), stbl].concat());
        let mdia = mp4_box(b"mdia", &[mdhd, hdlr, minf].concat());
        let trak = mp4_box(b"trak", &[tkhd, mdia].concat());
        mp4_box(b"moov", &[build_mvhd(1000, 1000, 2), trak].concat())
    };

    let moov_size = build_moov(0).len();
    let offset = (ftyp.len() + moov_size + 8) as u32;
    let moov = build_moov(offset);
    let mdat = mp4_box(b"mdat", &sample);
    [ftyp, moov, mdat].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack.windows(needle.len()).position(|w| w == needle)
    }

    #[test]
    fn png_has_valid_header_chunks_and_decodes() {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
            px[0] = (i * 7) as u8;
            px[1] = (i * 13) as u8;
            px[2] = 200;
            px[3] = 255;
        }
        let png = encode_png_rgba(16, 16, &rgba);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(find_subslice(&png, b"IHDR").is_some());
        assert!(find_subslice(&png, b"IDAT").is_some());
        assert!(find_subslice(&png, b"IEND").is_some());

        // Verify IHDR CRC
        let ihdr_crc_expected = u32::from_be_bytes(png[29..33].try_into().unwrap());
        assert_eq!(crc32(&png[12..29]), ihdr_crc_expected);

        // Verify pure-Rust image decoder decodes exact pixels
        let decoded = image::load_from_memory(&png).expect("decode PNG").to_rgba8();
        assert_eq!(decoded.dimensions(), (16, 16));
        assert_eq!(decoded.as_raw(), &rgba);
    }

    #[test]
    fn playable_h264_mp4_has_required_boxes_and_avcc_nalus() {
        let mp4 = generate_playable_h264_mp4(64, 64, 30, 15);
        assert_eq!(&mp4[4..8], b"ftyp");
        for marker in [
            b"moov", b"mvhd", b"trak", b"hdlr", b"vmhd", b"smhd", b"dinf", b"dref",
            b"stbl", b"stsd", b"avc1", b"avcC", b"mp4a", b"esds", b"stts", b"stsc",
            b"stss", b"stsz", b"stco", b"mdat",
        ] {
            assert!(
                find_subslice(&mp4, marker).is_some(),
                "missing MP4 box {:?}",
                std::str::from_utf8(marker)
            );
        }
        // Verify length-prefixed AVCC NALU in mdat (not Annex-B 0x00000001)
        let mdat_pos = find_subslice(&mp4, b"mdat").unwrap();
        let first_nalu_len = u32::from_be_bytes(mp4[mdat_pos + 4..mdat_pos + 8].try_into().unwrap());
        assert!(first_nalu_len > 100);
        assert_eq!(mp4[mdat_pos + 8] & 0x1F, 5); // IDR slice NALU
    }

    #[test]
    fn codec_probe_mp4_contains_expected_atoms() {
        let hdr10 = generate_codec_probe_mp4(CodecFixtureKind::Hdr10);
        assert!(find_subslice(&hdr10, b"hvc1").is_some());
        assert!(find_subslice(&hdr10, b"hvcC").is_some());
        let colr_pos = find_subslice(&hdr10, b"colr").unwrap();
        assert_eq!(&hdr10[colr_pos + 4..colr_pos + 8], b"nclx");
        assert_eq!(u16::from_be_bytes(hdr10[colr_pos + 10..colr_pos + 12].try_into().unwrap()), 16);

        let hlg = generate_codec_probe_mp4(CodecFixtureKind::Hlg);
        let hlg_colr = find_subslice(&hlg, b"colr").unwrap();
        assert_eq!(u16::from_be_bytes(hlg[hlg_colr + 10..hlg_colr + 12].try_into().unwrap()), 18);

        let dv = generate_codec_probe_mp4(CodecFixtureKind::DolbyVision);
        assert!(find_subslice(&dv, b"dvh1").is_some());
        assert!(find_subslice(&dv, b"hvcC").is_some());
        assert!(find_subslice(&dv, b"dvvC").is_some());

        let dd = generate_codec_probe_mp4(CodecFixtureKind::DolbyDigital);
        assert!(find_subslice(&dd, b"ac-3").is_some());
        assert!(find_subslice(&dd, b"dac3").is_some());

        let atmos = generate_codec_probe_mp4(CodecFixtureKind::DolbyAtmos);
        assert!(find_subslice(&atmos, b"ec-3").is_some());
        let dec3_pos = find_subslice(&atmos, b"dec3").unwrap();
        assert_eq!(atmos[dec3_pos + 9] & 0x01, 1); // JOC flag_ec3_extension_type_a
        assert_eq!(atmos[dec3_pos + 10], 16); // complexity_index_type_a
    }
}
