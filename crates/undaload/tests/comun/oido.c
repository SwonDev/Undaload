// Se pone entre la libmpv y macOS: apunta en qué instante va a salir cada pitido y deja el sonido en silencio, que
// las pruebas no suenan en el Mac de nadie. Lo usa `en_vivo_a_la_vez`.
#include <AudioUnit/AudioUnit.h>
#include <CoreAudio/CoreAudio.h>
#include <dlfcn.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

enum { CABEN = 256 };
static AURenderCallbackStruct suya;
static AudioStreamBasicDescription como;
static _Atomic uint64_t pitidos[CABEN];
static atomic_uint puestos;
static double callado = 1e9;
static AudioUnit _Atomic unidad;

// Al proceso de la app se le habla como lo hace el reproductor: una línea con un suceso.
static void decir(const char *que, double a) {
    char linea[160];
    int n = snprintf(linea, sizeof linea, "{\"SinHacer\":\"oido %s %.6f\"}\n", que, a);
    if (n > 0) (void)!write(1, linea, (size_t)n);
}

static double muestra(const AudioBufferList *l, UInt32 i) {
    const AudioBuffer *b = &l->mBuffers[0];
    UInt32 canal = i * b->mNumberChannels;
    if (como.mFormatFlags & kAudioFormatFlagIsFloat)
        return como.mBitsPerChannel == 64 ? ((const double *)b->mData)[canal] : ((const float *)b->mData)[canal];
    return como.mBitsPerChannel == 16 ? ((const int16_t *)b->mData)[canal] / 32768.0
                                      : ((const int32_t *)b->mData)[canal] / 2147483648.0;
}

static OSStatus pinchado(void *r, AudioUnitRenderActionFlags *f, const AudioTimeStamp *t, UInt32 bus, UInt32 n,
                         AudioBufferList *l) {
    OSStatus fin = suya.inputProc(suya.inputProcRefCon, f, t, bus, n, l);
    double hz = como.mSampleRate > 0 ? como.mSampleRate : 48000, base = AudioConvertHostTimeToNanos(t->mHostTime);
    for (UInt32 i = 0; i < n; i++) {
        if (fabs(muestra(l, i)) < 0.05) {
            callado += 1 / hz;
            continue;
        }
        if (callado > 0.2) {
            unsigned k = atomic_load(&puestos);
            atomic_store(&pitidos[k % CABEN], (uint64_t)(base + i / hz * 1e9));
            atomic_store(&puestos, k + 1);
        }
        callado = 0;
    }
    for (UInt32 i = 0; i < l->mNumberBuffers; i++) memset(l->mBuffers[i].mData, 0, l->mBuffers[i].mDataByteSize);
    return fin;
}

static double cuadros(AudioObjectID de, AudioObjectPropertySelector que) {
    AudioObjectPropertyAddress donde = {que, kAudioObjectPropertyScopeOutput, 0};
    UInt32 v = 0, mide = sizeof v;
    return AudioObjectGetPropertyData(de, &donde, 0, NULL, &mide, &v) ? 0 : v;
}

static void *contar(void *nada) {
    unsigned dichos = 0;
    AudioUnit de = NULL;
    for (;; usleep(5000)) {
        AudioUnit ahora = atomic_load(&unidad);
        if (ahora != de) {
            de = ahora;
            AudioDeviceID aparato = 0;
            UInt32 mide = sizeof aparato;
            AudioUnitGetProperty(de, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &aparato, &mide);
            double hz = 48000;
            AudioObjectPropertyAddress donde = {kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, 0};
            mide = sizeof hz;
            AudioObjectGetPropertyData(aparato, &donde, 0, NULL, &mide, &hz);
            AudioStreamID flujo = 0;
            donde = (AudioObjectPropertyAddress){kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput, 0};
            mide = sizeof flujo;
            AudioObjectGetPropertyData(aparato, &donde, 0, NULL, &mide, &flujo);
            // Lo que tarda el aparato en sonar después de recibirlo.
            decir("aparato", (cuadros(aparato, kAudioDevicePropertyLatency) + cuadros(flujo, kAudioStreamPropertyLatency)) / hz * 1e3);
        }
        for (unsigned hay = atomic_load(&puestos); dichos != hay; dichos++)
            decir("pitido", (double)atomic_load(&pitidos[dichos % CABEN]) / 1e9);
    }
    return nada;
}

__attribute__((constructor)) static void empezar(void) {
    pthread_t hilo;
    pthread_create(&hilo, NULL, contar, NULL);
    decir("listo", 0);
}

__attribute__((visibility("default"))) OSStatus AudioUnitSetProperty(AudioUnit u, AudioUnitPropertyID que,
                                                                     AudioUnitScope s, AudioUnitElement e,
                                                                     const void *d, UInt32 mide) {
    static OSStatus (*de_verdad)(AudioUnit, AudioUnitPropertyID, AudioUnitScope, AudioUnitElement, const void *, UInt32);
    if (!de_verdad) {
        void *marco = dlopen("/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox", RTLD_LAZY);
        de_verdad = dlsym(marco, "AudioUnitSetProperty");
    }
    if (que == kAudioUnitProperty_StreamFormat && s == kAudioUnitScope_Input && mide >= sizeof como) memcpy(&como, d, sizeof como);
    if (que == kAudioUnitProperty_SetRenderCallback && mide >= sizeof suya) {
        memcpy(&suya, d, sizeof suya);
        AURenderCallbackStruct mia = {pinchado, NULL};
        atomic_store(&unidad, u);
        return de_verdad(u, que, s, e, &mia, sizeof mia);
    }
    return de_verdad(u, que, s, e, d, mide);
}
