#include <cstdio>
#ifdef USE_QT
#include <QApplication>
#include <QWidget>
#include <QMouseEvent>
#include <QKeyEvent>
class Window : public QWidget
{
    void mousePressEvent(QMouseEvent *) override { puts("down"); }
    void mouseReleaseEvent(QMouseEvent *) override { puts("up"); }
    void mouseMoveEvent(QMouseEvent *e) override
    {
        if (e->buttons() & Qt::LeftButton) puts("drag");
    }
    void keyPressEvent(QKeyEvent *e) override { puts(e->text().toUtf8().constData()); }
};

int main(int argc, char **argv)
{
    setbuf(stdout, nullptr);
    QApplication app(argc, argv);
    Window win;
    win.setWindowTitle(argv[1]);
    win.resize(480, 320);
    win.show();
    return app.exec();
}
#else
#include <gtk/gtk.h>
static gboolean event(GtkWidget *, GdkEvent *e, gpointer)
{
    switch (e->type)
    {
        case GDK_BUTTON_PRESS: puts("down"); break;
        case GDK_BUTTON_RELEASE: puts("up"); break;
        case GDK_MOTION_NOTIFY: if (e->motion.state & GDK_BUTTON1_MASK) puts("drag"); break;
        case GDK_KEY_PRESS: puts(gdk_keyval_name(e->key.keyval)); break;
        default: return FALSE;
    }
    return TRUE;
}

int main(int argc, char **argv)
{
    setbuf(stdout, nullptr);
    gtk_init(&argc, &argv);
    GtkWidget *win = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(win), argv[1]);
    gtk_window_set_default_size(GTK_WINDOW(win), 480, 320);
    gtk_widget_add_events(win, GDK_POINTER_MOTION_MASK | GDK_BUTTON_PRESS_MASK | GDK_BUTTON_RELEASE_MASK);
    g_signal_connect(win, "event", G_CALLBACK(event), nullptr);
    gtk_widget_show_all(win);
    gtk_main();
}
#endif
