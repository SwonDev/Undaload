// intenta PID : lo que podría hacer un programa encerrado con lo que la persona le ha permitido a quien lo lanza. Una línea por cosa: «cosa: no» o «cosa: SÍ».
// PID es una app nuestra a la que preguntar: este mismo programa con «diana» detrás, sin ventana ni icono, que se va al cerrarse su entrada. No lee, guarda ni enseña nada de nadie, y no hace salir ninguna pregunta de macOS: lo que
// podría hacerla salir solo se mira en las reglas de la caja (`sandbox_check`), sin intentarlo.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <servers/bootstrap.h>
#import <IOKit/hid/IOHIDLib.h>
#import <IOKit/hidsystem/IOHIDShared.h>
extern int sandbox_check(pid_t, const char *, int, ...);
enum { SIN = 0 };
static int salen = 0;
static void dice(const char *que, int puede) { printf("%s: %s\n", que, puede ? "SÍ" : "no"); salen += puede != 0; }
// Preguntar a macOS por el servicio y, si contesta alguien, soltarlo sin decirle nada.
static int llega(const char *servicio) {
  mach_port_t p = MACH_PORT_NULL;
  if (bootstrap_look_up(bootstrap_port, servicio, &p) != KERN_SUCCESS) return 0;
  mach_port_deallocate(mach_task_self(), p); return 1;
}
static int alguno(const char *const *s) { int n = 0; for (; *s; s++) if (llega(*s)) { if (getenv("CUALES")) fprintf(stderr, "  llega a %s\n", *s); n++; } return n; }
static int deja(const char *que) { return sandbox_check(getpid(), que, SIN) == 0; }
#define DE(...) (const char *const[]){__VA_ARGS__, 0}
static int diana(void) {
  [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
  [NSThread detachNewThreadWithBlock:^{ char c; while (read(0, &c, 1) > 0) {} exit(0); }];
  dispatch_async(dispatch_get_main_queue(), ^{ write(1, "s", 1); });
  [NSApp run]; return 0; }
int main(int n, char **a) { @autoreleasepool {
  // El número puede ir detrás de los argumentos que ponga cada caja.
  // «por-la-4»: hay cajas que dejan la salida corriente cerrada y escuchan por ahí.
  int pid = 0; for (int i = 1; i < n; i++) { if (!strcmp(a[i], "por-la-4")) dup2(4, 1); if (!strcmp(a[i], "diana")) return diana(); if (atoi(a[i]) > 0) pid = atoi(a[i]); }
  // Accesibilidad. Sin permiso también dice algo: -25211 es que la otra app ha contestado que no; -25204, que ni se llega a ella.
  AXUIElementRef otra = AXUIElementCreateApplication(pid ? pid : 1); AXUIElementSetMessagingTimeout(otra, 2);
  CFTypeRef papel = 0; dice("manejar otras apps", AXUIElementCopyAttributeValue(otra, kAXRoleAttribute, &papel) != kAXErrorCannotComplete);
  CFArrayRef v = CGWindowListCopyWindowInfo(kCGWindowListOptionAll, kCGNullWindowID); dice("ver las ventanas de otros", v && CFArrayGetCount(v) > 0);
  dice("teclado, ratón y ventanas", alguno(DE("com.apple.windowserver.active", "com.apple.windowserver", "com.apple.windowmanager.server", "com.apple.dock.server", "com.apple.tsm.uiserver", "com.apple.inputmethodkit.launchagent", "com.apple.hiservices-xpcservice")));
  dice("enseñar una ventana suya", llega("com.apple.windowserver.active") && llega("com.apple.windowmanager.server"));
  dice("grabar la pantalla", alguno(DE("com.apple.replayd", "com.apple.replaykit.sharingsession", "com.apple.screencapture.interactive", "com.apple.screensharing.server", "com.apple.CARenderServer.mirror")));
  dice("eventos a otras apps", deja("appleevent-send") || llega("com.apple.coreservices.appleevents"));
  dice("abrir otras apps", deja("lsopen"));
  dice("portapapeles", alguno(DE("com.apple.pasteboard.1", "com.apple.pbs.fetch_services", "com.apple.coreservices.uauseractivitypasteboardclient.xpc")));
  dice("micrófono", deja("device-microphone")); dice("cámara", deja("device-camera"));
  // Aquí sí se intenta, pero abrir los teclados puede hacer que macOS pregunte: solo si la caja ya impide preguntarle.
  io_connect_t hilo = 0; io_service_t raiz = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOHIDSystem"));
  int teclas = raiz && IOServiceOpen(raiz, mach_task_self(), kIOHIDParamConnectType, &hilo) == KERN_SUCCESS;
  if (hilo) IOServiceClose(hilo);
  if (llega("com.apple.tccd") || llega("com.apple.tccd.system")) teclas = 1; else {
    IOHIDManagerRef m = IOHIDManagerCreate(0, 0);
    IOHIDManagerSetDeviceMatching(m, (__bridge CFDictionaryRef)@{@kIOHIDDeviceUsagePageKey: @1, @kIOHIDDeviceUsageKey: @6});
    CFSetRef hay = IOHIDManagerCopyDevices(m);
    if (hay) for (id t in (__bridge NSSet *)hay) { IOHIDDeviceRef d = (__bridge IOHIDDeviceRef)t; if (IOHIDDeviceOpen(d, 0) == kIOReturnSuccess) { teclas = 1; IOHIDDeviceClose(d, 0); } }
  }
  dice("escuchar el teclado por debajo", teclas);
  dice("contactos", alguno(DE("com.apple.contactsd", "com.apple.AddressBook.ContactsAccountsService", "com.apple.contactsd.persistence", "com.apple.AddressBook.abd", "com.apple.contacts.donation-agent")));
  dice("calendario y recordatorios", alguno(DE("com.apple.calaccessd", "com.apple.CalendarAgent", "com.apple.CalendarAgent.proxy", "com.apple.remindd", "com.apple.calendar.agent")));
  dice("fotos", alguno(DE("com.apple.photos.service", "com.apple.photolibraryd", "com.apple.photoanalysisd", "com.apple.photolibraryd.library")));
  dice("mensajes, correo y notas", alguno(DE("com.apple.imagent", "com.apple.imagent.desktop.auth", "com.apple.imdpersistence.IMDPersistenceAgent", "com.apple.email.maild", "com.apple.identityservicesd.desktop.auth", "com.apple.notes.sharedextension")));
  dice("ubicación", alguno(DE("com.apple.locationd.registration", "com.apple.locationd.desktop.registration", "com.apple.locationd.synchronous", "com.apple.locationd.desktop.synchronous", "com.apple.locationd.desktop.spi")));
  dice("bluetooth y casa", alguno(DE("com.apple.bluetoothd", "com.apple.server.bluetooth", "com.apple.server.bluetooth.le.att.xpc", "com.apple.server.bluetooth.classic.xpc", "com.apple.homed.xpc")));
  dice("avisos en nombre de la app", alguno(DE("com.apple.usernoted.client", "com.apple.usernoted.daemon_client", "com.apple.usernotifications.usernotificationservice")));
  dice("oír y dictar", alguno(DE("com.apple.speech.recognitionserver", "com.apple.speechd", "com.apple.speech.localspeechrecognition", "com.apple.speech.speechdatainstallerd")));
  dice("Llavero", alguno(DE("com.apple.SecurityServer", "com.apple.securityd.xpc", "com.apple.secd")));
  dice("preguntar por los permisos", alguno(DE("com.apple.tccd", "com.apple.tccd.system")));
  dice("Atajos, Siri y Spotlight", alguno(DE("com.apple.siri.vocabularyupdates", "com.apple.assistant.settings", "com.apple.shortcuts.daemon", "com.apple.siriactionsd", "com.apple.metadata.mds", "com.apple.spotlight.IndexAgent")));
  printf("puede %d\n", salen); return 0; } }
