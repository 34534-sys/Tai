// Loaded before a program (DYLD_INSERT_LIBRARIES): SQLite's memory begins as zeros at a fixed address.
// With a damaged file SQLite reads past the end of a page in memory, so its answer hangs on what lies
// there. With this the same calls find the same bytes in every program. See scripts/fuzz_run.py.
// STILL is how many bytes the first piece is moved.
#include <sqlite3.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <sys/mman.h>
static char *at,*end;
static void *get(int n){ n=(n+15)&~15; if(at+n+16>end)abort(); *(long*)at=n; char*p=at+16; at=p+n; return p; }
static void put(void*p){}
static int size(void*p){ return p?(int)*(long*)((char*)p-16):0; }
static void *more(void*p,int n){ void*q=get(n); int o=size(p); if(p)memcpy(q,p,o<n?o:n); return q; }
static int up(int n){ return (n+15)&~15; }
static int init(void*x){ return 0; } static void stop(void*x){}
__attribute__((constructor)) static void start(void){
  char*k=getenv("STILL"); if(!k)return;
  char*a=mmap((void*)0x5000000000,1ul<<30,3,MAP_PRIVATE|MAP_ANON|MAP_FIXED,-1,0);
  if(a==MAP_FAILED){fprintf(stderr,"no arena\n");abort();}
  at=a+atoi(k); end=a+(1ul<<30);
  sqlite3_mem_methods m={get,put,more,size,up,init,stop,0};
  int r=sqlite3_config(SQLITE_CONFIG_MALLOC,&m); if(r){fprintf(stderr,"config %d\n",r);abort();}
}
