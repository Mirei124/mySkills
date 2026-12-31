"""Dedicated GTK input fixture; writes only its own test state."""
import argparse
import json
import os
import secrets
import time
from pathlib import Path
import gi
gi.require_version('Gtk','3.0')
from gi.repository import Gtk, Gdk, GLib

if app_id := os.environ.get('WF_FIXTURE_APP_ID'):
    GLib.set_prgname(app_id)

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--state',type=Path,required=True)
parser.add_argument('--animate',action='store_true',help='Generate isolated capture damage with a periodic test label')
args=parser.parse_args()
token=secrets.token_hex(8)
window=Gtk.Window(title=os.environ.get('WF_FIXTURE_TITLE','Wayfire Computer Use Test '+token))
window.set_default_size(700,400)
box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=16)
box.set_border_width(24)
box.pack_start(Gtk.Label(label='Dedicated input test window'),False,False,0)
entry=Gtk.Entry()
entry.set_placeholder_text('Input test target')
box.pack_start(entry,False,False,0)
events=[]
ready_buttons=[]
last_edit=[0.]
status=Gtk.Label(label='No input received')
box.pack_start(status,False,False,0)
def changed(widget):
    last_edit[0]=time.monotonic()
    save_state()
    status.set_text('Test state updated')
def save_state(*unused):
    state={'pid':os.getpid(),'title':window.get_title(),'token':token,'active':window.is_active(),'entry_focused':entry.has_focus(),'text':entry.get_text(),'events':events[-100:]}
    temporary=args.state.with_suffix('.tmp')
    temporary.write_text(json.dumps(state,ensure_ascii=False))
    temporary.replace(args.state)
    return False
def pointer_event(widget,event):
    events.append({'type':event.type.value_nick,'x':round(event.x,1),'y':round(event.y,1),'button':getattr(event,'button',None)})
    save_state()
    return False
entry.add_events(Gdk.EventMask.POINTER_MOTION_MASK | Gdk.EventMask.SCROLL_MASK | Gdk.EventMask.SMOOTH_SCROLL_MASK)
for name in ('button-press-event','button-release-event','motion-notify-event','scroll-event'):
    entry.connect(name,pointer_event)
entry.connect('changed',changed)
entry.connect('notify::has-focus',save_state)
window.connect('notify::is-active',save_state)
if any(os.environ.get(flag) for flag in ('WF_UI_TEST','WF_ELEMENT_TEST','WF_IMAGE_VIEW_TEST')):
    verify_button=Gtk.Button(label='Verify location')
    def clicked(*unused):
        events.append({'type':'located-button-clicked'})
        save_state()
    verify_button.connect('clicked',clicked)
    box.pack_start(verify_button,False,False,0)
if os.environ.get('WF_TASK_TEST'):
    save_button = Gtk.Button(label='Save document')
    save_button.set_sensitive(False)
    box.pack_start(save_button,False,False,0)

    def save_document(*unused):
        args.state.with_suffix('.saved-document.txt').write_text(entry.get_text())
        events.append({'type':'document-saved'})
        save_state()

    def update_save_state():
        save_button.set_sensitive(bool(entry.get_text()) and time.monotonic() - last_edit[0] >= .55)
        return True

    save_button.connect('clicked', save_document)
    GLib.timeout_add(30, update_save_state)
if os.environ.get('WF_CONDITIONS_TEST'):
    changing_button = Gtk.Button(label='Temporary control')
    box.pack_start(changing_button,False,False,0)
    outcome = Gtk.Label(label='Preparing export')
    box.pack_start(outcome,False,False,0)
    slider = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
    slider.get_accessible().set_name('Export level')
    box.pack_start(slider,False,False,0)
    choices = Gtk.ListBox()
    choices.set_selection_mode(Gtk.SelectionMode.SINGLE)
    selected_row = Gtk.ListBoxRow()
    selected_row.get_accessible().set_name('Export choice')
    selected_row.add(Gtk.Label(label='Export choice'))
    choices.add(selected_row)
    box.pack_start(choices,False,False,0)

    def update_conditions():
        if args.state.with_suffix('.condition-disappear').exists():
            changing_button.hide()
        if args.state.with_suffix('.condition-text').exists():
            outcome.set_text('Ready for export')
        if args.state.with_suffix('.condition-value').exists():
            slider.set_value(60)
        if args.state.with_suffix('.condition-select').exists():
            choices.select_row(selected_row)
        return True
    GLib.timeout_add(30, update_conditions)
window.add(box)
window.connect('destroy',Gtk.main_quit)
window.show_all()
if os.environ.get('WF_UI_TEST'):
    def update_buttons():
        if args.state.with_suffix('.show-button').exists() and not ready_buttons:
            button=Gtk.Button(label='Save')
            button.set_sensitive(False)
            box.pack_start(button,False,False,0)
            button.show()
            ready_buttons.append(button)
        if ready_buttons and args.state.with_suffix('.enable-button').exists():
            ready_buttons[0].set_sensitive(True)
        if ready_buttons and len(ready_buttons)==1 and args.state.with_suffix('.duplicate-button').exists():
            button=Gtk.Button(label='Save')
            box.pack_start(button,False,False,0)
            button.show()
            ready_buttons.append(button)
        return True
    GLib.timeout_add(30,update_buttons)
if os.environ.get('WF_ELEMENT_TEST'):
    duplicate = Gtk.Button(label='Verify location')
    box.pack_start(duplicate,False,False,0)
    def update_target():
        verify_button.set_sensitive(not args.state.with_suffix('.disabled').exists())
        verify_button.set_margin_top(30 if args.state.with_suffix('.moved').exists() else 0)
        duplicate.set_visible(args.state.with_suffix('.duplicate').exists())
        return True
    GLib.timeout_add(30, update_target)
if args.animate:
    if os.environ.get('WF_ISOLATED_SESSION_TEST')=='1' or os.environ.get('WF_BENCHMARK'):
        Gtk.Settings.get_default().set_property('gtk-cursor-blink',False)
    ticks=[0]
    twins=[]
    def tick():
        if os.environ.get('WF_UI_TEST') and args.state.with_suffix('.twin').exists() and not twins:
            twin=Gtk.Window(title=window.get_title())
            twins.append(twin)
            twin.show_all()
        if args.state.with_suffix('.stable').exists():
            window.queue_draw()
            return True
        ticks[0]+=1
        status.set_text('Capture test frame '+str(ticks[0]))
        return True
    GLib.timeout_add(100,tick)
save_state()
Gtk.main()
