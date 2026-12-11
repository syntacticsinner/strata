package com.example.util;

/** Formats record names for display. */
public class Formatter {
    public static String format(String name) {
        return name.trim().toUpperCase();
    }

    public String describe(int width) {
        return "width=" + width;
    }
}
