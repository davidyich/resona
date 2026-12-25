#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <tlhelp32.h>
#include <initguid.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#if __has_include(<audioclientactivationparams.h>)
#include <audioclientactivationparams.h>
#else
// The process-loopback activation blob from the Windows SDK is absent in MinGW.
enum AUDIOCLIENT_ACTIVATION_TYPE {
    AUDIOCLIENT_ACTIVATION_TYPE_DEFAULT,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
};
enum PROCESS_LOOPBACK_MODE {
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
};
struct AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
    DWORD TargetProcessId;
    PROCESS_LOOPBACK_MODE ProcessLoopbackMode;
};
struct AUDIOCLIENT_ACTIVATION_PARAMS {
    AUDIOCLIENT_ACTIVATION_TYPE ActivationType;
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS ProcessLoopbackParams;
};
constexpr wchar_t VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK[] = L"VAD\\Process_Loopback";
static_assert(sizeof(AUDIOCLIENT_ACTIVATION_PARAMS) == 12);
#endif
#include <wrl/client.h>
#include <functiondiscoverykeys_devpkey.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <iostream>
#include <iterator>
#include <map>
#include <memory>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

using Microsoft::WRL::ComPtr;
using namespace std::chrono_literals;

namespace {
void emit(const std::string& value) {
    std::cout << value << '\n' << std::flush;
}

std::string jsonString(const std::string& value) {
    std::string output = "\"";
    for (unsigned char ch : value) {
        if (ch == '"' || ch == '\\') {
            output += '\\';
            output += static_cast<char>(ch);
        } else if (ch < 32) {
            char buffer[7]{};
            std::snprintf(buffer, sizeof(buffer), "\\u%04x", static_cast<unsigned int>(ch));
            output += buffer;
        } else {
            output += static_cast<char>(ch);
        }
    }
    return output + '"';
}

void reportError(const std::string& message) {
    emit("{\"type\":\"error\",\"message\":" + jsonString(message) + "}");
}

void check(HRESULT result, const char* operation) {
    if (SUCCEEDED(result)) return;
    char code[12]{};
    std::snprintf(code, sizeof(code), "0x%08lX", static_cast<unsigned long>(result));
    throw std::runtime_error(std::string(operation) + " failed (" + code + ")");
}

std::string utf8(const std::wstring& value) {
    const auto length = static_cast<int>(value.size());
    const int size = WideCharToMultiByte(CP_UTF8, 0, value.data(), length, nullptr, 0, nullptr, nullptr);
    std::string output(size, '\0');
    if (size > 0) WideCharToMultiByte(CP_UTF8, 0, value.data(), length, output.data(), size, nullptr, nullptr);
    return output;
}

struct CloseHandleDeleter {
    void operator()(HANDLE handle) const { CloseHandle(handle); }
};
using Handle = std::unique_ptr<void, CloseHandleDeleter>;

BOOL CALLBACK collectWindow(HWND window, LPARAM argument) {
    if (!IsWindowVisible(window) || GetWindow(window, GW_OWNER) != nullptr || GetWindowTextLengthW(window) == 0) {
        return TRUE;
    }
    DWORD pid = 0;
    GetWindowThreadProcessId(window, &pid);
    if (pid == 0) return TRUE;
    auto& apps = *reinterpret_cast<std::map<DWORD, std::string>*>(argument);
    if (apps.find(pid) != apps.end()) return TRUE;

    wchar_t buffer[4096]{};
    DWORD length = ARRAYSIZE(buffer);
    Handle process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid));
    if (process && QueryFullProcessImageNameW(process.get(), 0, buffer, &length)) {
        const std::wstring path(buffer, length);
        const auto separator = path.find_last_of(L"/\\");
        apps.emplace(pid, utf8(path.substr(separator == std::wstring::npos ? 0 : separator + 1)));
    } else {
        const int titleLength = GetWindowTextW(window, buffer, ARRAYSIZE(buffer));
        if (titleLength > 0) apps.emplace(pid, utf8(std::wstring(buffer, titleLength)));
    }
    return TRUE;
}

void listApps() {
    std::map<DWORD, std::string> apps;
    EnumWindows(collectWindow, reinterpret_cast<LPARAM>(&apps));
    std::string result = "{\"type\":\"apps\",\"apps\":[";
    bool first = true;
    for (const auto& [pid, name] : apps) {
        if (!first) result += ',';
        first = false;
        result += "{\"pid\":" + std::to_string(pid) + ",\"name\":" + jsonString(name) + "}";
    }
    emit(result + "]}");
}

std::string base64(const BYTE* data, size_t size) {
    constexpr char alphabet[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    std::string output;
    output.reserve((size + 2) / 3 * 4);
    for (size_t offset = 0; offset < size; offset += 3) {
        const size_t remaining = size - offset;
        const unsigned int a = data[offset];
        const unsigned int b = remaining > 1 ? data[offset + 1] : 0;
        const unsigned int c = remaining > 2 ? data[offset + 2] : 0;
        output += alphabet[a >> 2];
        output += alphabet[((a & 3) << 4) | (b >> 4)];
        output += remaining > 1 ? alphabet[((b & 15) << 2) | (c >> 6)] : '=';
        output += remaining > 2 ? alphabet[c & 63] : '=';
    }
    return output;
}

class Activation final : public IActivateAudioInterfaceCompletionHandler, public IAgileObject {
public:
    Activation() : completed(CreateEventW(nullptr, TRUE, FALSE, nullptr)) {}

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** object) override {
        if (!object) return E_POINTER;
        *object = nullptr;
        if (id == __uuidof(IUnknown) || id == __uuidof(IActivateAudioInterfaceCompletionHandler)) {
            *object = static_cast<IActivateAudioInterfaceCompletionHandler*>(this);
        } else if (id == __uuidof(IAgileObject)) {
            *object = static_cast<IAgileObject*>(this);
        } else {
            return E_NOINTERFACE;
        }
        AddRef();
        return S_OK;
    }

    ULONG STDMETHODCALLTYPE AddRef() override { return ++references; }

    ULONG STDMETHODCALLTYPE Release() override {
        const ULONG remaining = --references;
        if (remaining == 0) delete this;
        return remaining;
    }

    HRESULT STDMETHODCALLTYPE ActivateCompleted(IActivateAudioInterfaceAsyncOperation* operation) override {
        ComPtr<IUnknown> instance;
        HRESULT activationResult = E_FAIL;
        result = operation->GetActivateResult(&activationResult, &instance);
        if (SUCCEEDED(result)) result = activationResult;
        if (SUCCEEDED(result)) result = instance.As(&client);
        SetEvent(completed.get());
        return S_OK;
    }

    Handle completed;
    HRESULT result = E_FAIL;
    ComPtr<IAudioClient> client;

private:
    std::atomic<ULONG> references{1};
};

Handle runningProcess(DWORD pid) {
    Handle process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid));
    DWORD processStatus = 0;
    if (!process || !GetExitCodeProcess(process.get(), &processStatus) || processStatus != STILL_ACTIVE) {
        throw std::runtime_error("The chosen process (PID " + std::to_string(pid) + ") is unavailable.");
    }
    return process;
}

std::vector<DWORD> captureRoots(const std::vector<DWORD>& pids) {
    if (pids.size() <= 1) return pids;
    std::map<DWORD, FILETIME> selected;
    for (const DWORD pid : pids) {
        const auto process = runningProcess(pid);
        FILETIME created{}, exited{}, kernel{}, user{};
        if (!GetProcessTimes(process.get(), &created, &exited, &kernel, &user)) {
            throw std::runtime_error("Could not inspect selected process (PID " + std::to_string(pid) + ").");
        }
        selected.emplace(pid, created);
    }

    // A selected ancestor's WASAPI stream already contains the selected descendant.
    const HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) throw std::runtime_error("Could not inspect selected process trees.");
    const Handle snapshotHandle(snapshot);
    std::map<DWORD, DWORD> parents;
    PROCESSENTRY32W entry{};
    entry.dwSize = sizeof(entry);
    if (!Process32FirstW(snapshotHandle.get(), &entry)) {
        throw std::runtime_error("Could not inspect selected process trees.");
    }
    do {
        parents.emplace(entry.th32ProcessID, entry.th32ParentProcessID);
    } while (Process32NextW(snapshotHandle.get(), &entry));
    if (GetLastError() != ERROR_NO_MORE_FILES) throw std::runtime_error("Could not inspect selected process trees.");

    std::vector<DWORD> roots;
    for (const DWORD pid : pids) {
        if (parents.find(pid) == parents.end()) {
            throw std::runtime_error("The chosen process (PID " + std::to_string(pid) + ") is unavailable.");
        }
        DWORD ancestor = pid;
        bool covered = false;
        for (size_t depth = 0; depth < parents.size(); ++depth) {
            const auto parent = parents.find(ancestor);
            if (parent == parents.end() || parent->second == 0 || parent->second == pid) break;
            ancestor = parent->second;
            const auto selectedParent = selected.find(ancestor);
            // A recycled parent PID can point to a process newer than its apparent child.
            if (selectedParent != selected.end() && CompareFileTime(&selectedParent->second, &selected.at(pid)) < 0) {
                covered = true;
                break;
            }
        }
        if (!covered) roots.push_back(pid);
    }
    return roots;
}

ComPtr<IAudioClient> openProcess(DWORD pid) {
    const bool all = pid == 0;
    if (all) pid = GetCurrentProcessId();
    const auto process = runningProcess(pid);

    ComPtr<Activation> handler;
    handler.Attach(new Activation());
    if (!handler->completed) throw std::runtime_error("Could not create an audio activation event.");

    AUDIOCLIENT_ACTIVATION_PARAMS settings{};
    settings.ActivationType = AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK;
    settings.ProcessLoopbackParams.TargetProcessId = pid;
    settings.ProcessLoopbackParams.ProcessLoopbackMode = all
        ? PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
        : PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE;

    PROPVARIANT parameters{};
    parameters.vt = VT_BLOB;
    parameters.blob.cbSize = sizeof(settings);
    parameters.blob.pBlobData = reinterpret_cast<BYTE*>(&settings);
    ComPtr<IActivateAudioInterfaceAsyncOperation> operation;
    check(ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, __uuidof(IAudioClient),
                                      &parameters, handler.Get(), operation.GetAddressOf()), "Process loopback activation");
    if (WaitForSingleObject(handler->completed.get(), 3000) != WAIT_OBJECT_0) {
        throw std::runtime_error("Timed out activating process loopback.");
    }
    check(handler->result, "Process loopback");
    return handler->client;
}

ComPtr<IMMDeviceEnumerator> createEnumerator() {
    ComPtr<IMMDeviceEnumerator> enumerator;
    check(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&enumerator)),
          "Audio device enumerator");
    return enumerator;
}

struct FreeTaskMemory {
    void operator()(wchar_t* value) const { CoTaskMemFree(value); }
};

struct ScopedPropVariant {
    PROPVARIANT value{};
    ~ScopedPropVariant() { PropVariantClear(&value); }
};

// Pair endpoints by Windows device identity, never by model or localized name.
// Query the playback format only. Do not initialize a stream, open the input,
// or set the category of the actual recorder to Communications.
bool containerId(IPropertyStore* properties, GUID& id) {
    ScopedPropVariant value;
    if (!properties || FAILED(properties->GetValue(PKEY_Device_ContainerId, &value.value)) ||
        value.value.vt != VT_CLSID || !value.value.puuid) return false;
    id = *value.value.puuid;
    return !IsEqualGUID(id, GUID{});
}

bool headphones(IPropertyStore* properties) {
    ScopedPropVariant value;
    return properties && SUCCEEDED(properties->GetValue(PKEY_AudioEndpoint_FormFactor, &value.value)) &&
        value.value.vt == VT_UI4 && (value.value.ulVal == Headphones || value.value.ulVal == Headset);
}

const char* playbackWithMic(IMMDevice* output) {
    ComPtr<IAudioClient2> client;
    if (FAILED(output->Activate(__uuidof(IAudioClient2), CLSCTX_ALL, nullptr,
                               reinterpret_cast<void**>(client.GetAddressOf())))) return "unknown";
    AudioClientProperties props{};
    props.cbSize = sizeof(props);
    props.eCategory = AudioCategory_Communications;
    WAVEFORMATEX* format = nullptr;
    if (FAILED(client->SetClientProperties(&props)) ||
        FAILED(client->GetMixFormat(&format)) || !format) return "unknown";
    const bool stereo = format->nChannels >= 2 && format->nSamplesPerSec >= 32000;
    CoTaskMemFree(format);
    return stereo ? "stereo" : "limited";
}

void listMicrophones() {
    const auto enumerator = createEnumerator();
    ComPtr<IMMDeviceCollection> devices;
    check(enumerator->EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE, &devices), "Enumerating microphones");
    UINT count = 0;
    check(devices->GetCount(&count), "Counting microphones");

    ComPtr<IMMDevice> input, output;
    LPWSTR rawDefault = nullptr;
    if (SUCCEEDED(enumerator->GetDefaultAudioEndpoint(eCapture, eConsole, &input))) {
        input->GetId(&rawDefault);
    }
    const std::unique_ptr<wchar_t, FreeTaskMemory> defaultId(rawDefault);
    ComPtr<IPropertyStore> render;
    GUID outputId{};
    const bool paired = SUCCEEDED(enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &output)) &&
        SUCCEEDED(output->OpenPropertyStore(STGM_READ, &render)) && containerId(render.Get(), outputId);
    const char* playback = nullptr;

    std::string result = "{\"type\":\"microphones\",\"devices\":[";
    bool first = true;
    for (UINT index = 0; index < count; ++index) {
        ComPtr<IMMDevice> device;
        if (FAILED(devices->Item(index, &device))) continue;
        LPWSTR rawID = nullptr;
        const HRESULT status = device->GetId(&rawID);
        const std::unique_ptr<wchar_t, FreeTaskMemory> id(rawID);
        if (FAILED(status) || !id || !*id) continue;

        ComPtr<IPropertyStore> properties;
        ScopedPropVariant name;
        const bool hasName = SUCCEEDED(device->OpenPropertyStore(STGM_READ, &properties)) &&
            SUCCEEDED(properties->GetValue(PKEY_Device_FriendlyName, &name.value)) &&
            name.value.vt == VT_LPWSTR && name.value.pwszVal && *name.value.pwszVal;
        GUID inputId{};
        const bool shared = paired && containerId(properties.Get(), inputId) &&
            IsEqualGUID(outputId, inputId) && (headphones(render.Get()) || headphones(properties.Get()));
        if (shared && !playback) playback = playbackWithMic(output.Get());
        const bool selected = defaultId && _wcsicmp(id.get(), defaultId.get()) == 0;
        if (!first) result += ',';
        first = false;
        result += "{\"id\":" + jsonString(utf8(id.get())) +
            ",\"name\":" + jsonString(utf8(hasName ? name.value.pwszVal : id.get())) +
            ",\"isDefault\":" + (selected ? "true" : "false") +
            ",\"playback\":" + jsonString(shared ? playback : "separate") + "}";
    }
    emit(result + "]}");
}

ComPtr<IAudioClient> openEndpoint(bool loopback, const std::wstring& microphoneID) {
    const auto enumerator = createEnumerator();
    ComPtr<IMMDevice> device;
    const bool selectedMicrophone = !loopback && !microphoneID.empty();
    if (!selectedMicrophone) {
        check(enumerator->GetDefaultAudioEndpoint(loopback ? eRender : eCapture, eConsole, &device),
              "Default audio endpoint");
    } else {
        ComPtr<IMMEndpoint> endpoint;
        DWORD state = 0;
        EDataFlow flow = eAll;
        if (FAILED(enumerator->GetDevice(microphoneID.c_str(), &device)) ||
            FAILED(device->GetState(&state)) || state != DEVICE_STATE_ACTIVE ||
            FAILED(device.As(&endpoint)) || FAILED(endpoint->GetDataFlow(&flow)) || flow != eCapture) {
            throw std::runtime_error("The chosen microphone is unavailable.");
        }
    }
    ComPtr<IAudioClient> client;
    check(device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                           reinterpret_cast<void**>(client.GetAddressOf())),
          selectedMicrophone ? "Chosen microphone activation" : "Audio endpoint activation");
    return client;
}

struct Stream {
    const char* channel;
    ComPtr<IAudioClient> client;
    ComPtr<IAudioCaptureClient> capture;
    Handle event;
    bool started = false;
    bool received = false;
    UINT32 audibleSamples = 0;
    bool hasSignal() const { return received && audibleSamples >= 400; }
    UINT64 nextPacketTime = 0;

    explicit Stream(const char* name) : channel(name) {}
    ~Stream() { if (started) client->Stop(); }

    void open(bool loopback, DWORD pid, const std::wstring& microphoneID) {
        bool virtualEndpoint = loopback;
        if (loopback) {
            try {
                client = openProcess(pid);
            } catch (const std::exception&) {
                if (pid != 0) throw;
                virtualEndpoint = false;
            }
        }
        if (!virtualEndpoint) client = openEndpoint(loopback, microphoneID);
        WAVEFORMATEX format{};
        format.wFormatTag = WAVE_FORMAT_PCM;
        format.nChannels = 1;
        format.nSamplesPerSec = 16000;
        format.wBitsPerSample = 16;
        format.nBlockAlign = format.nChannels * (format.wBitsPerSample / 8);
        format.nAvgBytesPerSec = format.nSamplesPerSec * format.nBlockAlign;

        DWORD flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if (loopback) flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        // The process mixer uses an event-driven virtual endpoint. Polling still drains all queued packets.
        if (virtualEndpoint) {
            flags |= AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
            event.reset(CreateEventW(nullptr, FALSE, FALSE, nullptr));
            if (!event) throw std::runtime_error("Could not create a process audio event.");
        }
        check(client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, event ? 0 : 1000000, 0, &format, nullptr),
              "WASAPI stream initialization");
        if (event) check(client->SetEventHandle(event.get()), "Audio event registration");
        check(client->GetService(IID_PPV_ARGS(&capture)), "WASAPI capture service");
    }

    void start() {
        check(client->Start(), "WASAPI stream start");
        started = true;
    }
};

struct Packet {
    const char* channel;
    UINT64 time;
    std::vector<BYTE> bytes;
};

UINT64 nowHundredNanos() {
    LARGE_INTEGER counter{}, frequency{};
    QueryPerformanceCounter(&counter);
    QueryPerformanceFrequency(&frequency);
    const auto whole = counter.QuadPart / frequency.QuadPart;
    const auto remainder = counter.QuadPart % frequency.QuadPart;
    return whole * 10000000 + remainder * 10000000 / frequency.QuadPart;
}

void drain(Stream& stream, bool probe, std::vector<Packet>& packets, unsigned int maxPackets = ~0u) {
    if (!stream.started) return;
    UINT32 available = 0;
    check(stream.capture->GetNextPacketSize(&available), "Reading audio packet size");
    while (available > 0 && maxPackets-- > 0) {
        BYTE* data = nullptr;
        UINT32 frames = 0;
        DWORD flags = 0;
        UINT64 time = 0;
        check(stream.capture->GetBuffer(&data, &frames, &flags, nullptr, &time), "Reading audio packet");
        if (frames > 0) {
            stream.received = true;
            if (probe) {
                // Match the Mac probe. Ignore dither and short clicks, and never
                // dereference a potentially null WASAPI silent buffer.
                if (!(flags & AUDCLNT_BUFFERFLAGS_SILENT) && data && !stream.hasSignal()) {
                    for (UINT32 i = 0; i < frames; ++i) {
                        const int sample = static_cast<short>(data[2 * i] | (data[2 * i + 1] << 8));
                        if (sample >= 200 || sample <= -200) ++stream.audibleSamples;
                    }
                }
            } else {
                const UINT64 duration = frames * 625ULL;
                if ((flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR) || time == 0) {
                    // A queued batch can arrive at once. Advance by its sample count
                    // so adjacent packets without timestamps do not overlap.
                    time = stream.nextPacketTime;
                    if (time == 0 || (flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY)) {
                        const UINT64 now = nowHundredNanos();
                        if (now > duration) time = std::max(time, now - duration);
                    }
                }
                stream.nextPacketTime = time + duration;
                std::vector<BYTE> bytes(static_cast<size_t>(frames) * 2);
                if (!(flags & AUDCLNT_BUFFERFLAGS_SILENT) && data) std::copy_n(data, bytes.size(), bytes.data());
                packets.push_back({stream.channel, time, std::move(bytes)});
            }
        }
        check(stream.capture->ReleaseBuffer(frames), "Releasing audio packet");
        check(stream.capture->GetNextPacketSize(&available), "Reading audio packet size");
    }
}

std::atomic<bool> stopRequested = false;

class ProcessMix {
    static constexpr UINT64 sampleDuration = 625; // 100 ns units at 16 kHz.
    static constexpr size_t blockSize = 160;
    static constexpr UINT64 holdTime = 1000000; // 100 ms of WASAPI delivery skew.
    static constexpr UINT64 maxAge = 20000000;  // Bound memory if a source timestamp drifts.

    struct Block {
        std::array<int64_t, blockSize> samples{};
        size_t first = blockSize;
        size_t end = 0;
    };

    std::map<UINT64, Block> blocks;
    UINT64 emittedThrough = 0;
    const char* channel;

public:
    explicit ProcessMix(const char* name) : channel(name) {}

    void add(const std::vector<Packet>& packets, UINT64 now) {
        const UINT64 oldest = std::max(emittedThrough, now > maxAge ? (now - maxAge) / sampleDuration : 0);
        const UINT64 newest = (now + holdTime) / sampleDuration;
        for (const auto& packet : packets) {
            const UINT64 firstSample = (packet.time + sampleDuration / 2) / sampleDuration;
            const UINT64 end = std::min(newest, firstSample + packet.bytes.size() / 2);
            for (UINT64 position = std::max(oldest, firstSample); position < end;) {
                auto& block = blocks[position / blockSize];
                const size_t offset = position % blockSize;
                const size_t count = std::min<UINT64>(blockSize - offset, end - position);
                block.first = std::min(block.first, offset);
                block.end = std::max(block.end, offset + count);
                for (size_t i = 0; i < count; ++i) {
                    const size_t byte = 2 * (position - firstSample + i);
                    block.samples[offset + i] += static_cast<short>(packet.bytes[byte] | (packet.bytes[byte + 1] << 8));
                }
                position += count;
            }
        }
    }

    void flush(UINT64 now, bool stopping, std::vector<Packet>& packets) {
        const UINT64 cutoff = now > holdTime ? now - holdTime : 0;
        while (!blocks.empty()) {
            const auto next = blocks.begin();
            const UINT64 start = next->first * blockSize;
            if (!stopping && (start + blockSize) * sampleDuration > cutoff) break;
            const auto& block = next->second;
            std::vector<BYTE> bytes;
            bytes.reserve((block.end - block.first) * 2);
            for (size_t i = block.first; i < block.end; ++i) {
                const auto sample = static_cast<UINT16>(std::clamp<int64_t>(block.samples[i], -32768, 32767));
                bytes.push_back(static_cast<BYTE>(sample));
                bytes.push_back(static_cast<BYTE>(sample >> 8));
            }
            packets.push_back({channel, (start + block.first) * sampleDuration, std::move(bytes)});
            emittedThrough = start + blockSize;
            blocks.erase(next);
        }
    }
};

int runCapture(bool probe, bool mic, bool system, const std::vector<DWORD>& pids, const std::wstring& microphoneID) {
    Stream microphone("mic");
    std::vector<std::unique_ptr<Stream>> loopbacks;
    bool ready = true;
    auto open = [&](Stream& stream, bool loopbackChannel, DWORD pid) {
        try {
            stream.open(loopbackChannel, pid, microphoneID);
        } catch (const std::exception& error) {
            ready = false;
            const auto label = pid ? std::string(stream.channel) + " (PID " + std::to_string(pid) + ")" : stream.channel;
            reportError(label + ": " + error.what());
        }
    };
    if (mic) open(microphone, false, 0);
    if (system && (ready || probe)) {
        try {
            for (const DWORD pid : captureRoots(pids)) {
                auto stream = std::make_unique<Stream>("system");
                open(*stream, true, pid);
                if (!ready && !probe) return 1;
                loopbacks.push_back(std::move(stream));
            }
        } catch (const std::exception& error) {
            ready = false;
            reportError(std::string("system: ") + error.what());
        }
    }
    if (!ready && !probe) return 1;
    const bool mix = !probe && loopbacks.size() > 1;
    // Both output streams use the same origin even when the mixed blocks are held.
    UINT64 origin = mix ? nowHundredNanos() : 0;
    auto start = [&](Stream& stream) {
        if (!stream.capture) return;
        try {
            stream.start();
        } catch (const std::exception& error) {
            ready = false;
            reportError(std::string(stream.channel) + ": " + error.what());
        }
    };
    start(microphone);
    if (ready || probe) {
        for (const auto& loopback : loopbacks) {
            start(*loopback);
            if (!ready && !probe) return 1;
        }
    }
    if (ready) emit("{\"type\":\"ready\"}");
    if (!ready && !probe) return 1;
    if (!probe) {
        std::thread([] {
            std::string line;
            while (std::getline(std::cin, line) && line != "stop" && line != "stop\r") {}
            stopRequested.store(true);
        }).detach();
    }

    const auto deadline = std::chrono::steady_clock::now() + 3s;
    ProcessMix systemMix("system");
    ProcessMix delayedMicrophone("mic");
    auto output = [&](std::vector<Packet>& packets) {
        std::stable_sort(packets.begin(), packets.end(), [](const Packet& a, const Packet& b) { return a.time < b.time; });
        for (const auto& packet : packets) {
            if (origin == 0) origin = packet.time;
            const double elapsedMs = packet.time > origin ? static_cast<double>(packet.time - origin) / 10000 : 0;
            emit(std::string("{\"type\":\"audio\",\"channel\":\"") + packet.channel +
                 "\",\"at\":" + std::to_string(elapsedMs) +
                 ",\"data\":\"" + base64(packet.bytes.data(), packet.bytes.size()) + "\"}");
        }
    };
    while (!stopRequested.load() && (!probe || std::chrono::steady_clock::now() < deadline)) {
        std::vector<Packet> packets;
        std::vector<Packet> pending;
        auto read = [&](Stream& stream, std::vector<Packet>& destination) {
            try {
                drain(stream, probe, destination);
            } catch (const std::exception& error) {
                if (!probe) throw;
                reportError(std::string(stream.channel) + ": " + error.what());
                stream.client->Stop();
                stream.started = false;
                stream.received = false;
            }
        };
        auto& destination = mix ? pending : packets;
        read(microphone, destination);
        if (mix) {
            // Hold the mic by the same amount so pause and resume affect both channels together.
            delayedMicrophone.add(pending, nowHundredNanos());
            pending.clear();
        }
        for (const auto& loopback : loopbacks) {
            read(*loopback, destination);
            if (mix) {
                systemMix.add(pending, nowHundredNanos());
                pending.clear();
            }
        }
        if (mix) {
            const UINT64 now = nowHundredNanos();
            delayedMicrophone.flush(now, false, packets);
            systemMix.flush(now, false, packets);
        }
        if (probe && (!microphone.started || microphone.hasSignal()) &&
            std::all_of(loopbacks.begin(), loopbacks.end(), [](const auto& stream) {
                return !stream->started || stream->hasSignal();
            })) break;
        output(packets);
        std::this_thread::sleep_for(5ms);
    }
    if (!probe) {
        // Freeze every producer before draining its queued tail. Never wait for new
        // packets during shutdown, and tolerate a device that has disappeared.
        auto stop = [](Stream& stream) {
            if (stream.started && FAILED(stream.client->Stop())) stream.started = false;
        };
        stop(microphone);
        for (const auto& loopback : loopbacks) stop(*loopback);
        std::vector<Packet> tail;
        auto finish = [&](Stream& stream, ProcessMix& mixer) {
            if (!stream.started) return;
            std::vector<Packet> pending;
            try {
                // A stopped WASAPI stream has a finite queue. The extra bound also
                // protects shutdown against a misbehaving driver repeating packets.
                drain(stream, false, pending, 1024);
            } catch (const std::exception&) {
                // Preserve packets already read even if the device was invalidated.
            }
            stream.started = false;
            if (mix) {
                mixer.add(pending, nowHundredNanos());
            } else {
                tail.insert(tail.end(), std::make_move_iterator(pending.begin()),
                            std::make_move_iterator(pending.end()));
            }
        };
        finish(microphone, delayedMicrophone);
        for (const auto& loopback : loopbacks) finish(*loopback, systemMix);
        output(tail);
    }
    if (mix) {
        std::vector<Packet> packets;
        delayedMicrophone.flush(0, true, packets);
        systemMix.flush(0, true, packets);
        output(packets);
    }
    if (probe) {
        const bool systemReceived = std::any_of(loopbacks.begin(), loopbacks.end(),
                                                [](const auto& stream) { return stream->received; });
        const bool systemSignal = std::any_of(loopbacks.begin(), loopbacks.end(),
                                              [](const auto& stream) { return stream->hasSignal(); });
        emit(std::string("{\"type\":\"probe\",\"mic\":") + (microphone.received ? "true" : "false") +
             ",\"system\":" + (systemReceived ? "true" : "false") +
             ",\"micSignal\":" + (microphone.hasSignal() ? "true" : "false") +
             ",\"systemSignal\":" + (systemSignal ? "true" : "false") + "}");
    }
    return 0;
}

struct COMApartment {
    COMApartment() { check(CoInitializeEx(nullptr, COINIT_MULTITHREADED), "COM initialization"); }
    ~COMApartment() { CoUninitialize(); }
};
}  // namespace

int wmain(int argc, wchar_t** argv) {
    const std::string command = argc > 1 ? utf8(argv[1]) : "list";
    if (command == "list" && argc <= 2) {
        listApps();
        return 0;
    }
    if (command == "microphones" && argc == 2) {
        try {
            const COMApartment apartment;
            listMicrophones();
            return 0;
        } catch (const std::exception& error) {
            reportError(error.what());
            return 1;
        }
    }
    const std::string mode = argc > 2 ? utf8(argv[2]) : "both";
    const std::string pidText = argc > 3 ? utf8(argv[3]) : "0";
    if ((command != "probe" && command != "record") || (mode != "system" && mode != "mic" && mode != "both") ||
        argc > 5) {
        reportError("Usage: capture list | microphones | [probe|record] [system|mic|both] [pid[,pid...]] [deviceID]");
        return 2;
    }
    std::vector<DWORD> pids;
    try {
        for (size_t start = 0;;) {
            const size_t comma = pidText.find(',', start);
            const std::string field = pidText.substr(start, comma == std::string::npos ? comma : comma - start);
            if (field.empty() || field.find_first_not_of("0123456789") != std::string::npos) {
                throw std::invalid_argument("Invalid PID");
            }
            const DWORD pid = std::stoul(field);
            if (pid == 0 && (start != 0 || comma != std::string::npos)) throw std::invalid_argument("Invalid PID");
            if (std::find(pids.begin(), pids.end(), pid) == pids.end()) pids.push_back(pid);
            if (comma == std::string::npos) break;
            start = comma + 1;
        }
    } catch (const std::exception&) {
        reportError("The chosen process IDs are invalid.");
        return 2;
    }

    try {
        const COMApartment apartment;
        return runCapture(command == "probe", mode != "system", mode != "mic", pids, argc > 4 ? argv[4] : L"");
    } catch (const std::exception& error) {
        reportError(error.what());
        if (command == "probe") {
            emit("{\"type\":\"probe\",\"mic\":false,\"system\":false}");
            return 0;
        }
        return 1;
    }
}
