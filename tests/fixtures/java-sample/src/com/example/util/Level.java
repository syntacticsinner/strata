package com.example.util;

public enum Level {
    LOW,
    MEDIUM,
    HIGH(3);

    private final int rank;

    Level(int rank) {
        this.rank = rank;
    }

    Level() {
        this(0);
    }

    public int rank() {
        return rank;
    }
}
