// Optional Wayfire integration. Export source counters only, never input contents.
#include <wayfire/core.hpp>
#include <wayfire/plugin.hpp>
#include <wayfire/seat.hpp>
#include <wayfire/view.hpp>
#include <wayfire/scene.hpp>
#include <wayfire/plugins/ipc/ipc-method-repository.hpp>
#include <wayfire/plugins/common/shared-core-data.hpp>
#include <wayfire/signal-definitions.hpp>
#include <chrono>
#include <cstdint>
#include <limits>

extern "C" {
#include <wlr/backend/libinput.h>
#include <wlr/types/wlr_keyboard.h>
#include <wlr/types/wlr_pointer.h>
#include <wlr/types/wlr_touch.h>
#include <wlr/types/wlr_virtual_keyboard_v1.h>
#include <wlr/types/wlr_virtual_pointer_v1.h>
}

namespace
{
enum class source { physical, synthetic, unverified };

source classify(wlr_input_device *device)
{
    if (!device)
    {
        return source::unverified;
    }

    auto& core = wf::get_core();
    auto *keyboards = core.protocols.vkbd_manager;
    if (keyboards)
    {
        wlr_virtual_keyboard_v1 *keyboard;
        wl_list_for_each(keyboard, &keyboards->virtual_keyboards, link)
        {
            if (device == &keyboard->keyboard.base)
            {
                return source::synthetic;
            }
        }
    }
    auto *pointers = core.protocols.vptr_manager;
    if (pointers)
    {
        wlr_virtual_pointer_v1 *pointer;
        wl_list_for_each(pointer, &pointers->virtual_pointers, link)
        {
            if (device == &pointer->pointer.base)
            {
                return source::synthetic;
            }
        }
    }

    return wlr_input_device_is_libinput(device) ? source::physical : source::unverified;
}

uint64_t target_id(wf::scene::node_t *node)
{
    auto view = wf::node_to_view(node);
    if (!view || !view->is_mapped() || view->role != wf::VIEW_ROLE_TOPLEVEL)
    {
        return 0;
    }
    return view->get_id();
}

wf::json_t input_targets(wf::json_t request)
{
    if (!request["kind"].is_string())
    {
        return wf::ipc::json_error("Input target kind is required");
    }
    auto& core = wf::get_core();
    const auto kind = request["kind"].as_string();
    auto response = wf::ipc::json_ok();
    response["targets"] = wf::json_t::array();
    auto targets = response["targets"];
    if (kind == "keyboard")
    {
        if (!core.seat)
        {
            return wf::ipc::json_error("Keyboard seat unavailable");
        }
        targets.append(target_id(core.seat->get_active_node().get()));
    } else if (kind == "cursor")
    {
        targets.append(target_id(core.get_cursor_focus().get()));
    } else if (kind == "points" && request["points"].is_array() && request["points"].size() <= 1000)
    {
        const auto scene = core.scene();
        if (!scene)
        {
            return wf::ipc::json_error("Input scene unavailable");
        }
        auto points = request["points"];
        for (size_t index = 0; index < points.size(); ++index)
        {
            auto point = points[index];
            if ((!point["x"].is_int64() && !point["x"].is_uint64()) ||
                (!point["y"].is_int64() && !point["y"].is_uint64()))
            {
                return wf::ipc::json_error("Invalid input target point");
            }
            const auto coordinate = [] (wf::json_reference_t value)
            {
                return value.is_int64() ? double(value.as_int64()) : double(value.as_uint64());
            };
            const auto x = coordinate(point["x"]);
            const auto y = coordinate(point["y"]);
            if (x < std::numeric_limits<int32_t>::min() || x > std::numeric_limits<int32_t>::max() ||
                y < std::numeric_limits<int32_t>::min() || y > std::numeric_limits<int32_t>::max())
            {
                return wf::ipc::json_error("Input target point out of bounds");
            }
            auto match = scene->find_node_at({x, y});
            targets.append(target_id(match ? match->node.get() : nullptr));
        }
    } else
    {
        return wf::ipc::json_error("Invalid input target query");
    }
    return response;
}

class input_activity final : public wf::plugin_interface_t
{
    wf::shared_data::ref_ptr_t<wf::ipc::method_repository_t> methods;
    uint64_t generation = 0, physical = 0, synthetic = 0, unverified = 0;

    void record(source event_source)
    {
        switch (event_source)
        {
          case source::physical:
            ++physical;
            break;
          case source::synthetic:
            ++synthetic;
            break;
          case source::unverified:
            ++unverified;
            break;
        }
    }

    template<class Event>
    using input = wf::input_event_signal<Event>;

    wf::signal::connection_t<input<wlr_keyboard_key_event>> key = [this] (auto *signal)
    {
        record(classify(signal->device));
    };

    template<class Event>
    void pointer_event(input<Event> *signal)
    {
        auto *device = signal->device;
        if (!device && signal->event && signal->event->pointer)
        {
            device = &signal->event->pointer->base;
        }
        record(classify(device));
    }

    wf::signal::connection_t<input<wlr_pointer_button_event>> button = [this] (auto *signal)
    {
        pointer_event(signal);
    };
    wf::signal::connection_t<input<wlr_pointer_motion_event>> motion = [this] (auto *signal)
    {
        pointer_event(signal);
    };
    wf::signal::connection_t<input<wlr_pointer_motion_absolute_event>> absolute = [this] (auto *signal)
    {
        pointer_event(signal);
    };
    wf::signal::connection_t<input<wlr_pointer_axis_event>> axis = [this] (auto *signal)
    {
        pointer_event(signal);
    };
    wf::signal::connection_t<input<wlr_touch_down_event>> touch = [this] (auto *signal)
    {
        record(classify(signal->device ? signal->device :
            (signal->event && signal->event->touch ? &signal->event->touch->base : nullptr)));
    };

#ifdef WF_TAKEOVER_TEST
#include "takeover-test-hooks.hpp"
#endif

  public:
    void init() override
    {
        auto& core = wf::get_core();
        generation = std::chrono::steady_clock::now().time_since_epoch().count();
        core.connect(&key);
        core.connect(&button);
        core.connect(&motion);
        core.connect(&absolute);
        core.connect(&axis);
        core.connect(&touch);
        methods->register_method("computer-use/input-targets", input_targets);
        methods->register_method("computer-use/input-activity", [this] (wf::json_t)
        {
            auto result = wf::ipc::json_ok();
            result["generation"] = generation;
            result["physical"] = physical;
            result["synthetic"] = synthetic;
            result["unverified"] = unverified;
            return result;
        });
#ifdef WF_TAKEOVER_TEST
        register_test_methods();
#endif
    }

    void fini() override
    {
        methods->unregister_method("computer-use/input-activity");
        methods->unregister_method("computer-use/input-targets");
#ifdef WF_TAKEOVER_TEST
        unregister_test_methods();
#endif
    }
};
}

DECLARE_WAYFIRE_PLUGIN(input_activity);
