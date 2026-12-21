df <- data.frame(id=0:1999999)
a <- df[df$id >= 100000L,,drop=FALSE]
b <- a[a$id < 1900000L,,drop=FALSE]
cc <- head(b,1500000L)
cat(nrow(a), nrow(b), nrow(cc), sprintf("%.0f",sum(cc$id)), "\n")
