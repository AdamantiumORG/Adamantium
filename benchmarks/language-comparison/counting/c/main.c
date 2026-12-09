#include <stdio.h>
int main(void) {
    int count = 0;
    for (int i = 0; i < 1000000; ++i) {
        count += 1;
    }
    printf("%d\n", count);
    return 0;
}
