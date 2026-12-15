// Offline, mono 16 kHz float PCM. A new WebRTC state per independent trial.
// Render and capture share a clock. Never feed the simulated path delay.
#include <modules/audio_processing/include/audio_processing.h>
#include <cmath>
#include <cstddef>

extern "C" int cancel_echo(const float* render, const float* capture, float* output,
                           size_t samples) noexcept {
    if (!render || !capture || !output || !samples || samples % 160) return -1;
    try {
        rtc::scoped_refptr<webrtc::AudioProcessing> apm = webrtc::AudioProcessingBuilder().Create();
        if (!apm) return -2;
        webrtc::AudioProcessing::Config config;
        config.echo_canceller.enabled = true;
        config.echo_canceller.mobile_mode = false;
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
            for (size_t j=i; j<i+160; ++j)
                if (!std::isfinite(output[j])) return -6;
        }
        return 0;
    } catch (...) { return -7; }
}
