# Run with Rscript benchmarks/stats/reference.R
x <- c(0, 1, 2, 3, 4)
y <- c(1.1, 2.9, 5, 7.1, 8.9)
z <- c(7, -3, 2, 9.5, 10, 10)
fit <- lm(y ~ x)
values <- c(mean(z), median(z), sd(z), var(z),
            quantile(z, c(0, .1, .25, .75, 1), type=7),
            as.numeric(summary(z)), as.numeric(scale(z)), cor(x,y),
            coef(fit), predict(fit, data.frame(x=5)))
cat(sprintf("%.17g",values),sep="\n")
