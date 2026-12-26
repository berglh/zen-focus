int main(int argc, char *argv[]) {
    asm(
        "loop: \n"
        "nop\n"
        "jmp loop\n"
    );
    return 0;
}