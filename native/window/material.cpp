#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <dwmapi.h>
#include <dispatcherqueue.h>
#include <windows.ui.composition.interop.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/Windows.UI.Composition.Desktop.h>
#include <cstdio>
#include <cmath>
#include <algorithm>
#include <memory>
#include <unordered_map>

using namespace winrt;
using namespace Windows::UI::Composition;
using namespace Windows::UI::Composition::Desktop;
namespace {
struct Material {
  Compositor compositor{nullptr};
  DesktopWindowTarget target{nullptr};
  ContainerVisual root{nullptr};
  CompositionBackdropBrush brush{nullptr};
};
// Electron invokes the helper on the owning HWND thread. Keep composition and
// its dispatcher on that thread, rather than dispatching HWND work elsewhere.
thread_local Windows::System::DispatcherQueueController queue{nullptr};
thread_local std::unordered_map<HWND, std::unique_ptr<Material>> materials;
void ensureQueue() {
  if (Windows::System::DispatcherQueue::GetForCurrentThread()) return;
  if (!queue) {
    DispatcherQueueOptions options{sizeof(DispatcherQueueOptions), DQTYPE_THREAD_CURRENT, DQTAT_COM_STA};
    check_hresult(CreateDispatcherQueueController(options,
      reinterpret_cast<ABI::Windows::System::IDispatcherQueueController**>(put_abi(queue))));
  }
}
}
extern "C" __declspec(dllexport) void resona_material_release(uintptr_t handle) noexcept {
  auto hwnd = reinterpret_cast<HWND>(handle);
  auto it = materials.find(hwnd);
  if (it == materials.end()) return;
  if (it->second) {
    try { it->second->target.Root(nullptr); it->second->target.Close(); } catch (...) {}
  }
  materials.erase(it);
}
extern "C" __declspec(dllexport) int resona_material(uintptr_t handle, const double* rects, int count) noexcept {
  auto hwnd = reinterpret_cast<HWND>(handle);
  if (!IsWindow(hwnd) || GetWindowThreadProcessId(hwnd, nullptr) != GetCurrentThreadId() ||
      count < 0 || count > 16 || (count && !rects)) return 0;
  const char* stage = "dispatcher";
  try {
    for (int i = 0; i < count * 6; ++i) if (!std::isfinite(rects[i])) return 0;
    ensureQueue();
    auto& value = materials[hwnd];
    if (!value) {
      auto next = std::make_unique<Material>();
      stage = "compositor";
      next->compositor = Compositor();
      // Host backdrop brush samples the desktop with the system's native blur.
      // It is used only by the clipped shape visuals below, never the HWND.
      stage = "host brush attribute";
      BOOL enabled = TRUE;
      check_hresult(DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &enabled, sizeof(enabled)));
      stage = "desktop target";
      auto interop = next->compositor.as<ABI::Windows::UI::Composition::Desktop::ICompositorDesktopInterop>();
      check_hresult(interop->CreateDesktopWindowTarget(hwnd, FALSE,
        reinterpret_cast<ABI::Windows::UI::Composition::Desktop::IDesktopWindowTarget**>(put_abi(next->target))));
      stage = "host brush";
      next->brush = next->compositor.CreateHostBackdropBrush();
      next->root = next->compositor.CreateContainerVisual();
      next->target.Root(next->root);
      value = std::move(next);
    }
    stage = "rounded surfaces";
    auto replacement = value->compositor.CreateContainerVisual();
    for (int i = 0; i < count; ++i) {
      const auto* r = rects + i * 6;
      if (r[2] <= 0 || r[3] <= 0 || r[5] <= 0) continue;
      auto geometry = value->compositor.CreateRoundedRectangleGeometry();
      geometry.Size({float(r[2]), float(r[3])});
      float radius = float((std::min)({(std::max)(0.0, r[4]), r[2] / 2, r[3] / 2}));
      geometry.CornerRadius({radius, radius});
      auto visual = value->compositor.CreateSpriteVisual();
      visual.Brush(value->brush);
      visual.Clip(value->compositor.CreateGeometricClip(geometry));
      visual.Size({float(r[2]), float(r[3])});
      visual.Offset({float(r[0]), float(r[1]), 0});
      visual.Opacity(float((std::min)(1.0, r[5])));
      replacement.Children().InsertAtTop(visual);
    }
    value->root.Children().RemoveAll();
    value->root.Children().InsertAtTop(replacement);
    return 1;
  } catch (...) {
    auto hr = winrt::to_hresult();
    std::fprintf(stderr, "Resona Composition %s failed: 0x%08x\n", stage, static_cast<unsigned>(hr.value));
    resona_material_release(handle);
    return 0;
  }
}
