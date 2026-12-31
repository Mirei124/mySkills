// Headless, disposable compositor only. Deliver directly to known test surfaces.
#include <wayfire/core.hpp>
#include <wayfire/seat.hpp>
#include <wayfire/plugin.hpp>
#include <linux/input-event-codes.h>
#include <chrono>
#include <cstdio>
extern "C" {
#include <wlr/interfaces/wlr_keyboard.h>
#include <wlr/types/wlr_seat.h>
}

class probe_t : public wf::plugin_interface_t
{
    wl_event_source *timer = nullptr;
    wlr_seat *seats[2]{};
    wlr_keyboard keyboards[2]{};
    int phase = 0;

    int tick()
    {
        auto& core = wf::get_core();
        wayfire_view views[2]{};
        for (auto view : core.get_all_views())
        {
            if (!view->is_mapped()) continue;
            auto title = view->get_title();
            if (title.starts_with("UserProbe")) views[0] = view;
            if (title.starts_with("AgentProbe")) views[1] = view;
        }
        if (!views[0] || !views[1])
        {
            wl_event_source_timer_update(timer, 100);
            return 0;
        }
        if (phase == 0)
        {
            core.seat->focus_view(views[0]);
            wl_event_source_timer_update(timer, 600);
            phase++;
            return 0;
        }
        using namespace std::chrono;
        uint32_t now = duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count();
        for (int i = 0; i < 2; ++i)
        {
            auto seat = seats[i];
            auto surface = views[i]->get_keyboard_focus_surface();
            if (!surface) return 0;
            int x = 90 + i * 40;
            if (phase == 1)
            {
                wlr_seat_pointer_notify_enter(seat, surface, x, 140);
                wlr_seat_keyboard_notify_enter(seat, surface, nullptr, 0, &keyboards[i].modifiers);
            }
            if (phase == 2 || phase == 4)
                wlr_seat_pointer_notify_button(seat, now, BTN_LEFT, WL_POINTER_BUTTON_STATE_PRESSED);
            if (phase == 3 || phase == 7)
                wlr_seat_pointer_notify_button(seat, now, BTN_LEFT, WL_POINTER_BUTTON_STATE_RELEASED);
            if (phase == 5)
                wlr_seat_pointer_notify_motion(seat, now, x + 60, 140);
            if (phase == 6 || phase == 8)
            {
                int key = i ? KEY_B : KEY_A;
                wlr_seat_keyboard_notify_key(seat, now, key, WL_KEYBOARD_KEY_STATE_PRESSED);
                wlr_seat_keyboard_notify_key(seat, now, key, WL_KEYBOARD_KEY_STATE_RELEASED);
            }
            wlr_seat_pointer_notify_frame(seat);
            if (seat->pointer_state.focused_surface != surface ||
                seat->keyboard_state.focused_surface != surface ||
                core.seat->get_active_view() != views[0])
                fprintf(stderr, "PROBE_FOCUS_MISMATCH %d %d\n", i, phase);
        }
        if (++phase <= 9) wl_event_source_timer_update(timer, phase == 9 ? 600 : 140);
        else fprintf(stderr, "PROBE_DONE %s | %s\n", views[0]->get_title().c_str(), views[1]->get_title().c_str());
        return 0;
    }

  public:
    void init() override
    {
        if (!getenv("WLR_BACKENDS") || std::string(getenv("WLR_BACKENDS")) != "headless") return;
        auto& core = wf::get_core();
        seats[0] = core.get_current_seat();
        seats[1] = wlr_seat_create(core.display, "agent");
        static const wlr_keyboard_impl impl{"probe", nullptr};
        auto context = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
        auto map = xkb_keymap_new_from_names(context, nullptr, XKB_KEYMAP_COMPILE_NO_FLAGS);
        for (int i = 0; i < 2; ++i)
        {
            wlr_keyboard_init(&keyboards[i], &impl, "probe");
            wlr_keyboard_set_keymap(&keyboards[i], map);
            wlr_seat_set_keyboard(seats[i], &keyboards[i]);
            wlr_seat_set_capabilities(seats[i], WL_SEAT_CAPABILITY_POINTER | WL_SEAT_CAPABILITY_KEYBOARD);
        }
        xkb_keymap_unref(map);
        xkb_context_unref(context);
        timer = wl_event_loop_add_timer(core.ev_loop, [](void *p) {
            return static_cast<probe_t*>(p)->tick();
        }, this);
        wl_event_source_timer_update(timer, 100);
    }

    void fini() override
    {
        if (!timer) return;
        wl_event_source_remove(timer);
        wlr_seat_destroy(seats[1]);
        for (auto& keyboard : keyboards) wlr_keyboard_finish(&keyboard);
    }
};

DECLARE_WAYFIRE_PLUGIN(probe_t)
