path <- commandArgs(trailingOnly = TRUE)[1]
start <- proc.time()[["elapsed"]]
sales <- read.csv(path, stringsAsFactors = FALSE, colClasses = c("integer","character","integer","integer"))
selected <- sales[sales$price > 500L, c("category","price")]
totals <- rowsum(cbind(total = selected$price, orders = rep.int(1L, nrow(selected))),
                 selected$category, reorder = TRUE)
totals <- cbind(totals, average = totals[,1] / totals[,2])
cat((proc.time()[["elapsed"]] - start) * 1000, "\n")
options(digits = 16)
write.table(totals, quote = FALSE, col.names = FALSE)
