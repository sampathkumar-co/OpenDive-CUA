// Offline, mono 16 kHz float PCM. A new WebRTC state per independent trial.
// Render and capture share a clock. Never feed the simulated path delay.
#include <modules/audio_processing/include/audio_processing.h>
#include <array>
#include <cmath>
#include <cstddef>

extern "C" int cancel_echo_linear(const float* render, const float* capture, float* output, float* linear,
                           size_t samples) noexcept {
    if (!render || !capture || !output || !linear || !samples || samples % 160) return -1;
    try {
        rtc::scoped_refptr<webrtc::AudioProcessing> apm = webrtc::AudioProcessingBuilder().Create();
        if (!apm) return -2;
        webrtc::AudioProcessing::Config config;
        config.echo_canceller.enabled = true;
        config.echo_canceller.mobile_mode = false;
        config.echo_canceller.export_linear_aec_output = true;
        config.noise_suppression.enabled = false;
        config.gain_controller1.enabled = false;
        config.gain_controller2.enabled = false;
        apm->ApplyConfig(config);
        const webrtc::StreamConfig mono(16000, 1);
        float scratch[160];
        for (size_t i=0; i<samples; i+=160) {
            const float* reference[] = {render+i};
            const float* microphone[] = {capture+i};
            float* reverse[] = {scratch};
            float* cleaned[] = {output+i};
            if (apm->ProcessReverseStream(reference, mono, mono, reverse)) return -3;
            if (apm->set_stream_delay_ms(0)) return -4;
            if (apm->ProcessStream(microphone, mono, mono, cleaned)) return -5;
            std::array<float,160> tap{};
            if (!apm->GetLinearAecOutput(rtc::ArrayView<std::array<float,160>>(&tap,1))) return -8;
            for (size_t j=0; j<160; ++j) {
                // WebRTC 1.3 AudioBuffer internal FloatS16 units.
                linear[i+j] = tap[j] / 32768.f;
                if (!std::isfinite(output[i+j]) || !std::isfinite(linear[i+j])) return -6;
            }
        }
        return 0;
    } catch (...) { return -7; }
}
