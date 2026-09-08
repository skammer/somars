//! Streaming AAC-LC/HE-AAC decoding, including MPEG-2 ADTS and SBR/PS.
use fdk_aac::dec::{Decoder, DecoderError, Transport};
use rodio::Source;
use std::{
    io::{self, Read},
    time::Duration,
};

pub(crate) struct AacSource<R> {
    reader: R,
    decoder: Decoder,
    input: [u8; 8192],
    input_start: usize,
    input_end: usize,
    pcm: [i16; 8192],
    offset: usize,
    length: usize,
    channels: u16,
    sample_rate: u32,
    finished: bool,
}

fn decode_error(error: DecoderError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

impl<R: Read> AacSource<R> {
    pub(crate) fn new(reader: R) -> io::Result<Self> {
        let mut decoder = Decoder::new(Transport::Adts);
        decoder.set_max_output_channels(2).map_err(decode_error)?;
        let mut source = Self {
            reader,
            decoder,
            input: [0; 8192],
            input_start: 0,
            input_end: 0,
            pcm: [0; 8192],
            offset: 0,
            length: 0,
            channels: 0,
            sample_rate: 0,
            finished: false,
        };
        if !source.next_frame()? {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "empty AAC stream",
            ));
        }
        Ok(source)
    }

    fn next_frame(&mut self) -> io::Result<bool> {
        let mut bytes_read = 0;
        loop {
            match self.decoder.decode_frame(&mut self.pcm) {
                Ok(()) => {
                    let info = self.decoder.stream_info();
                    let channels = info.numChannels as u16;
                    let sample_rate = info.sampleRate as u32;
                    let length = self.decoder.decoded_frame_size();
                    if channels == 0
                        || sample_rate == 0
                        || length == 0
                        || length > self.pcm.len()
                        || (self.channels != 0
                            && (self.channels != channels || self.sample_rate != sample_rate))
                    {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "invalid or changed AAC output format",
                        ));
                    }
                    self.channels = channels;
                    self.sample_rate = sample_rate;
                    self.length = length;
                    self.offset = 0;
                    return Ok(true);
                }
                Err(error)
                    if error == DecoderError::NOT_ENOUGH_BITS
                        || error == DecoderError::TRANSPORT_SYNC_ERROR => {}
                Err(error) => return Err(decode_error(error)),
            }
            if self.input_start == self.input_end {
                self.input_end = self.reader.read(&mut self.input)?;
                self.input_start = 0;
                if self.input_end == 0 {
                    return Ok(false);
                }
                bytes_read += self.input_end;
                if bytes_read > 1024 * 1024 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "AAC synchronization limit exceeded",
                    ));
                }
            }
            let consumed = self
                .decoder
                .fill(&self.input[self.input_start..self.input_end])
                .map_err(decode_error)?;
            if consumed == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "AAC decoder made no progress",
                ));
            }
            self.input_start += consumed;
        }
    }
}

impl<R: Read> Iterator for AacSource<R> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.finished {
            return None;
        }
        if self.offset == self.length {
            match self.next_frame() {
                Ok(true) => {}
                result => {
                    if let Err(error) = result {
                        tracing::warn!(%error, "AAC decoding stopped");
                    }
                    self.finished = true;
                    return None;
                }
            }
        }
        let sample = self.pcm[self.offset] as f32 / 32768.0;
        self.offset += 1;
        Some(sample)
    }
}

impl<R: Read> Source for AacSource<R> {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.length - self.offset)
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_empty_and_non_audio_input() {
        assert!(AacSource::new(io::Cursor::new(Vec::<u8>::new())).is_err());
        assert!(AacSource::new(io::Cursor::new(b"not an AAC stream")).is_err());
    }
}
