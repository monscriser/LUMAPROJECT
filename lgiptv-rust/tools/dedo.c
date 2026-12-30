// Nunca use 116 (KEY_POWER): desliga a TV.
// Aperta teclas no dispositivo do controle da TV (como administrador), para testes de ponta a ponta.
// uso: dedo /dev/input/event1 intervalo_ms tecla[*vezes][@segurar_ms] ... | w<ms> espera
#include <fcntl.h>
#include <linux/input.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <unistd.h>
static int f;
static void ev(int t, int c, int v) { struct input_event e; memset(&e, 0, sizeof e); e.type = t; e.code = c; e.value = v; if (write(f, &e, sizeof e) != sizeof e) perror("write"); }
int main(int n, char **a) {
  if (n < 4 || (f = open(a[1], O_WRONLY)) < 0) { perror("abrir"); return 1; }
  int gap = atoi(a[2]);
  for (int i = 3; i < n; i++) {
    if (a[i][0] == 'w') { usleep(atoi(a[i] + 1) * 1000); continue; }
    char *m = strchr(a[i], '*'), *h = strchr(a[i], '@'), *n2 = strchr(a[i], '~');
    int c = atoi(a[i]), k = m ? atoi(m + 1) : 1, hold = h ? atoi(h + 1) : n2 ? atoi(n2 + 1) : 70;
    if (c == 116) { fprintf(stderr, "116 desliga a TV: ignorada\n"); continue; }
    while (k--) {
      struct timeval t; gettimeofday(&t, 0);
      ev(EV_KEY, c, 1); ev(EV_SYN, SYN_REPORT, 0);
      printf("tecla %d %lld\n", c, t.tv_sec * 1000000LL + t.tv_usec);
      /* @ms: segura; ~ms: segura com a repetição que o controle manda */
      if (n2) { usleep(500000); for (int x = 500; x < hold; x += 110) { ev(EV_KEY, c, 2); ev(EV_SYN, SYN_REPORT, 0); usleep(110000); } }
      else usleep(hold * 1000);
      ev(EV_KEY, c, 0); ev(EV_SYN, SYN_REPORT, 0);
      if (gap > hold) usleep((gap - hold) * 1000);
    }
  }
  return 0;
}
