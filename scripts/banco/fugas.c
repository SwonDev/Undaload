// Apunta cada conexión, envío y consulta de nombres de un proceso, y por qué interfaz está atado su
// socket. Se carga con DYLD_INSERT_LIBRARIES en las pruebas, nunca en la app. La usa `fugas.sh`.
#include <arpa/inet.h>
#include <errno.h>
#include <net/if.h>
#include <netdb.h>
#include <netinet/in.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
#include <fcntl.h>

#define CAMBIAR(nueva, vieja)                                                                       \
    __attribute__((used)) static struct {                                                          \
        const void *n, *v;                                                                         \
    } _cambio_##vieja __attribute__((section("__DATA,__interpose"))) = {                           \
        (const void *)(unsigned long)&nueva, (const void *)(unsigned long)&vieja};

static void apuntar(const char *linea) {
    const char *ruta = getenv("UNDALOAD_FUGAS");
    int previo = errno;
    if (ruta) {
        int f = open(ruta, O_WRONLY | O_CREAT | O_APPEND, 0600);
        if (f >= 0) {
            write(f, linea, strlen(linea));
            close(f);
        }
    }
    errno = previo;
}

static void destino(const char *que, int s, const struct sockaddr *a) {
    if (!a || (a->sa_family != AF_INET && a->sa_family != AF_INET6)) return;
    char ip[INET6_ADDRSTRLEN] = "?", nombre[IF_NAMESIZE] = "", linea[256];
    unsigned indice = 0;
    socklen_t largo = sizeof indice;
    int puerto, previo = errno;
    if (a->sa_family == AF_INET) {
        const struct sockaddr_in *v4 = (const void *)a;
        inet_ntop(AF_INET, &v4->sin_addr, ip, sizeof ip);
        puerto = ntohs(v4->sin_port);
        getsockopt(s, IPPROTO_IP, IP_BOUND_IF, &indice, &largo);
    } else {
        const struct sockaddr_in6 *v6 = (const void *)a;
        inet_ntop(AF_INET6, &v6->sin6_addr, ip, sizeof ip);
        puerto = ntohs(v6->sin6_port);
        getsockopt(s, IPPROTO_IPV6, IPV6_BOUND_IF, &indice, &largo);
    }
    if (indice) if_indextoname(indice, nombre);
    snprintf(linea, sizeof linea, "%s %s %s %d\n", indice ? nombre : "SIN-ATAR", que, ip, puerto);
    errno = previo;
    apuntar(linea);
}

static int mi_connect(int s, const struct sockaddr *a, socklen_t n) {
    destino("connect", s, a);
    return connect(s, a, n);
}
CAMBIAR(mi_connect, connect)

static int mi_connectx(int s, const sa_endpoints_t *e, sae_associd_t i, unsigned f, const struct iovec *v,
                       unsigned c, size_t *l, sae_connid_t *id) {
    destino("connectx", s, e ? e->sae_dstaddr : NULL);
    return connectx(s, e, i, f, v, c, l, id);
}
CAMBIAR(mi_connectx, connectx)

static ssize_t mi_sendto(int s, const void *d, size_t n, int f, const struct sockaddr *a, socklen_t l) {
    destino("sendto", s, a);
    return sendto(s, d, n, f, a, l);
}
CAMBIAR(mi_sendto, sendto)

static ssize_t mi_sendmsg(int s, const struct msghdr *m, int f) {
    destino("sendmsg", s, m ? m->msg_name : NULL);
    return sendmsg(s, m, f);
}
CAMBIAR(mi_sendmsg, sendmsg)

static int mi_getaddrinfo(const char *n, const char *p, const struct addrinfo *h, struct addrinfo **r) {
    char linea[512];
    struct in6_addr nada;
    // Una dirección escrita en cifras no se pregunta a nadie.
    if (n && inet_pton(AF_INET, n, &nada) != 1 && inet_pton(AF_INET6, n, &nada) != 1) {
        snprintf(linea, sizeof linea, "SIN-ATAR dns %s 0\n", n);
        apuntar(linea);
    }
    return getaddrinfo(n, p, h, r);
}
CAMBIAR(mi_getaddrinfo, getaddrinfo)
