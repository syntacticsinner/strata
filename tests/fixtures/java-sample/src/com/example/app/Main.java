package com.example.app;

import com.example.util.Formatter;
import java.util.List;
import java.util.*;

/**
 * Entry point for the Java fixture.
 */
public class Main {
    private static int count;

    public static void main(String[] args) {
        List<String> names = Arrays.asList("a", "b");
        for (String name : names) {
            System.out.println(Formatter.format(name));
        }
        new Worker().run();
        Runnable r = () -> helper();
        r.run();
    }

    static void helper() {
        count++;
    }

    static class Worker {
        void run() {
            helper();
        }
    }
}
