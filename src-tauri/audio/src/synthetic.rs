//! Unit-test CPAL backend. The opt-in integration test uses the real WASAPI host.
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Data, DeviceDescription, DeviceDescriptionBuilder, DeviceId, Error, ErrorKind,
    InputCallbackInfo, InputStreamTimestamp, OutputCallbackInfo, SampleFormat, StreamConfig,
    StreamInstant, SupportedBufferSize, SupportedStreamConfig, SupportedStreamConfigRange,
};
use std::{fmt, time::Duration};

pub(crate) fn default_host() -> cpal::Host {
    cpal::platform::CustomHost::from_host(Host).into()
}

struct Host;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct Endpoint(&'static str, SampleFormat, bool);

const DEVICES: [Endpoint; 7] = [
    Endpoint("Mic", SampleFormat::F32, true),
    Endpoint("Speakers", SampleFormat::F32, false),
    Endpoint("16-bit", SampleFormat::I16, true),
    Endpoint("24-bit", SampleFormat::I24, true),
    Endpoint("32-bit", SampleFormat::I32, true),
    Endpoint("Unsupported", SampleFormat::U8, true),
    Endpoint("Display", SampleFormat::F32, false),
];

thread_local! {
    static DEFAULT_OUTPUT: std::cell::Cell<Endpoint> = const { std::cell::Cell::new(DEVICES[1]) };
}

pub(crate) fn switch_output(display: bool) {
    DEFAULT_OUTPUT.set(DEVICES[if display { 6 } else { 1 }]);
}

impl HostTrait for Host {
    type Device = Endpoint;
    type Devices = std::array::IntoIter<Endpoint, 7>;
    fn is_available() -> bool {
        true
    }
    fn devices(&self) -> Result<Self::Devices, Error> {
        Ok(DEVICES.into_iter())
    }
    fn default_input_device(&self) -> Option<Self::Device> {
        Some(DEVICES[0])
    }
    fn default_output_device(&self) -> Option<Self::Device> {
        Some(DEFAULT_OUTPUT.get())
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl DeviceTrait for Endpoint {
    type Stream = Stream;
    type SupportedInputConfigs = std::iter::Empty<SupportedStreamConfigRange>;
    type SupportedOutputConfigs = Self::SupportedInputConfigs;
    fn description(&self) -> Result<DeviceDescription, Error> {
        Ok(DeviceDescriptionBuilder::new(self.0).build())
    }
    fn id(&self) -> Result<DeviceId, Error> {
        Ok(DeviceId::new(cpal::HostId::Custom, self.0))
    }
    fn supported_input_configs(&self) -> Result<Self::SupportedInputConfigs, Error> {
        Ok(std::iter::empty())
    }
    fn supported_output_configs(&self) -> Result<Self::SupportedOutputConfigs, Error> {
        Ok(std::iter::empty())
    }
    fn supports_input(&self) -> bool {
        self.2
    }
    fn supports_output(&self) -> bool {
        !self.2
    }
    fn default_input_config(&self) -> Result<SupportedStreamConfig, Error> {
        Ok(SupportedStreamConfig::new(
            2,
            48_000,
            SupportedBufferSize::Unknown,
            self.1,
        ))
    }
    fn default_output_config(&self) -> Result<SupportedStreamConfig, Error> {
        self.default_input_config()
    }
    fn build_input_stream_raw<D, E>(
        &self,
        _: StreamConfig,
        format: SampleFormat,
        mut data: D,
        mut error: E,
        _: Option<Duration>,
    ) -> Result<Self::Stream, Error>
    where
        D: FnMut(&Data, &InputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        let ts = InputStreamTimestamp {
            callback: StreamInstant::new(0, 10_000_000),
            capture: StreamInstant::ZERO,
        };
        let info = InputCallbackInfo::new(ts);
        fn deliver<T: cpal::SizedSample>(
            value: T,
            info: &InputCallbackInfo,
            mut data: impl FnMut(&Data, &InputCallbackInfo),
        ) {
            let mut samples = [value; 960];
            // SAFETY: the format and length describe this typed buffer exactly.
            // CPAL borrows it only until the synchronous callback returns.
            let buffer =
                unsafe { Data::from_parts(samples.as_mut_ptr().cast(), samples.len(), T::FORMAT) };
            data(&buffer, info);
        }
        match format {
            SampleFormat::F32 => deliver(
                if self.0 == "Display" {
                    0.5_f32
                } else {
                    0.25_f32
                },
                &info,
                &mut data,
            ),
            SampleFormat::I16 => deliver(8_192_i16, &info, &mut data),
            SampleFormat::I24 => deliver(cpal::I24::new(2_097_152).unwrap(), &info, &mut data),
            SampleFormat::I32 => deliver(536_870_912_i32, &info, &mut data),
            _ => return Err(ErrorKind::UnsupportedConfig.into()),
        }
        error(ErrorKind::Xrun.into());
        Ok(Stream)
    }
    fn build_output_stream_raw<D, E>(
        &self,
        _: StreamConfig,
        _: SampleFormat,
        _: D,
        _: E,
        _: Option<Duration>,
    ) -> Result<Self::Stream, Error>
    where
        D: FnMut(&mut Data, &OutputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        Err(ErrorKind::UnsupportedOperation.into())
    }
}

struct Stream;
impl StreamTrait for Stream {
    fn play(&self) -> Result<(), Error> {
        Ok(())
    }
    fn pause(&self) -> Result<(), Error> {
        Ok(())
    }
    fn now(&self) -> StreamInstant {
        StreamInstant::ZERO
    }
    fn buffer_size(&self) -> Result<cpal::FrameCount, Error> {
        Ok(480)
    }
}

#[test]
fn host_exposes_only_synthetic_capture_and_never_plays_sound() {
    assert!(Host::is_available());
    let speakers = Host.default_output_device().unwrap();
    assert_eq!(speakers.to_string(), "Speakers");
    assert_eq!(speakers.supported_input_configs().unwrap().count(), 0);
    assert_eq!(speakers.supported_output_configs().unwrap().count(), 0);
    let config = speakers.default_output_config().unwrap();
    let output = speakers.build_output_stream::<f32, _, _>(
        config.into(),
        |_, _| panic!(),
        |_| panic!(),
        None,
    );
    assert!(matches!(output, Err(e) if e.kind() == ErrorKind::UnsupportedOperation));
    let invalid =
        speakers.build_input_stream::<u8, _, _>(config.into(), |_, _| panic!(), |_| panic!(), None);
    assert!(matches!(invalid, Err(e) if e.kind() == ErrorKind::UnsupportedConfig));
    let stream = Stream;
    stream.play().unwrap();
    assert_eq!(stream.buffer_size().unwrap(), 480);
    stream.pause().unwrap();
    assert_eq!(stream.now(), StreamInstant::ZERO);
}
